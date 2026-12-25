//! Findings in CSS that a compiler wrote, with the place in the file that
//! somebody wrote.

use crate::files;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use ubis_analysis::source_map::{Map, Origin, address, embedded, unescape};
use ubis_analysis::{Diagnostic, Label, Source};
use ubis_compiler::clean;
use ubis_syntax::LineIndex;

/// Files of which a line may be shown. A map can name any file.
const STYLES: [&str; 10] = [
    "scss", "sass", "less", "styl", "css", "pcss", "postcss", "vue", "svelte", "astro",
];

/// Source maps, read when they are needed.
pub struct Origins<'a> {
    sources: &'a [Source],
    read: HashMap<usize, Option<Loaded>>,
}

struct Loaded {
    map: Map,
    lines: LineIndex,
    /// The files behind the addresses in the map.
    files: Vec<Option<PathBuf>>,
    texts: HashMap<usize, Option<String>>,
}

impl<'a> Origins<'a> {
    pub fn new(sources: &'a [Source]) -> Self {
        Origins {
            sources,
            read: HashMap::new(),
        }
    }

    /// Is there a map for this file that can be used?
    pub fn readable(&mut self, source: usize) -> bool {
        let s = &self.sources[source];
        self.read.entry(source).or_insert_with(|| load(s)).is_some()
    }

    /// Where the text at `offset` comes from.
    pub fn of(&mut self, source: usize, offset: usize) -> Option<Origin> {
        let s = &self.sources[source];
        let l = self
            .read
            .entry(source)
            .or_insert_with(|| load(s))
            .as_mut()?;
        // Read before, as the map only borrows it.
        let (line, column) = l.lines.locate(&s.text, offset);
        let from = l.map.source(line, column)?;
        if !l.texts.contains_key(&from) {
            let text = l.map.contents[from].clone();
            let file = || l.files[from].as_deref().and_then(ours);
            l.texts.insert(from, text.or_else(file));
        }
        let text = l.texts[&from].as_deref();
        let mut out = l.map.origin(&s.text, &l.lines, offset, text)?;
        match &l.files[from] {
            Some(p) => out.file = files::display(p),
            // What somebody gave to the compiler as text.
            None if out.file.is_empty() || out.file.starts_with("data:") => return None,
            None => {}
        }
        // A stylesheet without a compiler in between says nothing new.
        (out.file != s.path).then_some(out)
    }

    fn label(&mut self, l: &mut Label) {
        l.origin = self.of(l.source, l.span.start);
    }

    /// Adds them to the findings.
    pub fn add(&mut self, found: &mut [Diagnostic]) {
        for d in found {
            let all = d.labels.iter_mut().chain(&mut d.more);
            all.for_each(|l| self.label(l));
        }
    }
}

fn load(s: &Source) -> Option<Loaded> {
    if !s.path.ends_with(".css") {
        return None;
    }
    let address = address(&s.text)?;
    let mut dir = Path::new(&s.path).parent()?.to_path_buf();
    let text = match embedded(address) {
        Some(text) => text,
        None if address.contains(':') || address.starts_with(['/', '\\']) => return None,
        None => {
            let name = String::from_utf8(unescape(address)).ok()?;
            let path = clean(&dir.join(name));
            dir = path.parent()?.to_path_buf();
            files::read(&path).ok()?
        }
    };
    let mut map = Map::parse(&text)?;
    if marked(Path::new(&s.path)) {
        map.after_mark();
    }
    Some(Loaded {
        files: map.sources.iter().map(|a| file(&dir, a)).collect(),
        map,
        lines: LineIndex::new(&s.text),
        texts: HashMap::new(),
    })
}

/// Whether a file begins with a byte order mark.
fn marked(path: &Path) -> bool {
    let mut start = [0; 3];
    let read = fs::File::open(path).and_then(|mut f| f.read_exact(&mut start));
    read.is_ok() && start == *b"\xef\xbb\xbf"
}

/// The file that an address in a map means. `None` for other addresses.
fn file(dir: &Path, address: &str) -> Option<PathBuf> {
    let name = String::from_utf8(unescape(address)).ok()?;
    if name.is_empty() || name.ends_with('/') {
        return None;
    }
    if let Some(rest) = name.strip_prefix("webpack://") {
        return packed(dir, rest);
    }
    let path = match name.strip_prefix("file://") {
        // `file:///C:/a` and `file:///a`
        Some(p) if p.as_bytes().get(2) == Some(&b':') => PathBuf::from(&p[1..]),
        Some(p) => PathBuf::from(p),
        // `C:/a` has a letter, and `https:` more.
        None if name.find(':').is_some_and(|i| i > 1) => return None,
        // Lightning CSS writes `/a/b.css` as `a/b.css`, if it is not told the
        // directory of the project.
        None => {
            let (near, root) = (dir.join(&name), Path::new("/").join(&name));
            if !near.is_file() && root.is_file() {
                root
            } else {
                near
            }
        }
    };
    Some(short(clean(&path)))
}

/// From the current directory, if it is below that. Either can have been
/// reached through a link, or by the short name that Windows gives it.
fn short(path: PathBuf) -> PathBuf {
    let Ok(here) = std::env::current_dir() else {
        return path;
    };
    let below = |p: &Path, h: &Path| p.strip_prefix(h).ok().map(Path::to_path_buf);
    let real = || below(&path.canonicalize().ok()?, &here.canonicalize().ok()?);
    // A relative one is from here already.
    let found = if path.is_absolute() || path.has_root() || path.starts_with("..") {
        below(&path, &here).or_else(real)
    } else {
        None
    };
    found.unwrap_or(path)
}

/// What webpack and Rspack write: `webpack://name/./src/a.css`, from the
/// directory of the project, which the address does not say.
fn packed(dir: &Path, rest: &str) -> Option<PathBuf> {
    let (_, name) = rest.split_once('/')?;
    // After `?` is something that tells files of the same name apart.
    let name = name.split('?').next().unwrap_or(name);
    let there = |d: &Path| Some(clean(&d.join(name))).filter(|p| p.is_file());
    let dir = clean(&std::env::current_dir().ok()?.join(dir));
    let mut projects = dir.ancestors().filter(|d| d.join("package.json").is_file());
    projects.find_map(there).map(short)
}

/// The text of a file with styles below the current directory.
fn ours(path: &Path) -> Option<String> {
    let kind = path.extension()?.to_str()?;
    let real = path.canonicalize().ok()?;
    let here = std::env::current_dir().ok()?.canonicalize().ok()?;
    let fine = STYLES.contains(&kind) && real.starts_with(here);
    fine.then(|| files::read(&real).ok())?
}
