//! Which files of a project are worth reading, without being told.

use crate::files;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use ubis_analysis::Source;
use ubis_compiler::{MARKUP, clean};

/// Directories that usually hold output, for projects without git.
const OUTPUT: [&str; 8] = [
    "dist",
    "build",
    "out",
    "coverage",
    "target",
    "public/build",
    "vendor",
    "bower_components",
];

/// Stylesheets in other languages. What they compile to can be read.
const OTHERS: [&str; 5] = [".scss", ".sass", ".less", ".styl", ".pcss"];

/// Pages in languages that are not read.
const PAGES: [&str; 17] = [
    ".mdx",
    ".php",
    ".erb",
    ".haml",
    ".slim",
    ".pug",
    ".ejs",
    ".hbs",
    ".mustache",
    ".njk",
    ".twig",
    ".liquid",
    ".jinja",
    ".j2",
    ".cshtml",
    ".razor",
    ".heex",
];

#[derive(Clone, Default)]
pub struct Found {
    /// Ordinary CSS.
    pub css: Vec<Source>,
    /// `.ubis.css`
    pub extended: Vec<PathBuf>,
    pub markup: Vec<Source>,
    /// How many files were left out, by reason.
    pub skipped: BTreeMap<String, usize>,
}

/// Everything below these paths, or exactly these files. What git ignores is
/// left out, unless the path itself is ignored: then somebody wants it.
pub fn discover(paths: &[PathBuf], skip: &[PathBuf]) -> Result<Found, String> {
    let mut out = Found::default();
    let list = listed(paths, &mut out)?;
    sort(list, &below(skip), &files::read, &mut out)?;
    Ok(out)
}

/// The files below these paths, and whether somebody named them.
fn listed(paths: &[PathBuf], out: &mut Found) -> Result<Vec<(PathBuf, bool)>, String> {
    let mut list: Vec<(PathBuf, bool)> = Vec::new();
    for p in paths {
        if !p.exists() {
            return Err(format!("{}: there is no such file", files::display(p)));
        }
        if p.is_file() {
            list.push((p.clone(), true));
            continue;
        }
        let known = tracked(p).filter(|l| !l.is_empty());
        let found = match known {
            Some(l) => l,
            None => {
                let mut all = Vec::new();
                files::walk(p, &[""], &mut all)?;
                let output = |f: &PathBuf| {
                    let below = files::display(f.strip_prefix(p).unwrap_or(f));
                    let dir = |d: &&str| {
                        below.starts_with(&format!("{d}/")) || below.contains(&format!("/{d}/"))
                    };
                    OUTPUT.iter().any(dir)
                };
                let (left, all): (Vec<_>, Vec<_>) = all.into_iter().partition(output);
                let css = |f: &&PathBuf| f.extension().is_some_and(|e| e == "css");
                let n = left.iter().filter(css).count();
                if n > 0 {
                    let why =
                        "`.css` in a directory for output, such as `dist`: name it to check it";
                    *out.skipped.entry(why.into()).or_default() += n;
                }
                all
            }
        };
        list.extend(found.into_iter().map(|f| (f, false)));
    }
    Ok(list)
}

/// Whether a file is in one of these directories. It need not exist.
fn below(dirs: &[PathBuf]) -> impl Fn(&Path) -> bool {
    let dirs: Vec<PathBuf> = dirs.iter().filter_map(|s| s.canonicalize().ok()).collect();
    move |p| {
        let known = |f: &Path| dirs.iter().any(|d| f.starts_with(d));
        let real = |p: &Path| p.canonicalize().ok();
        !dirs.is_empty() && p.ancestors().find_map(real).is_some_and(|f| known(&f))
    }
}

/// Puts each file where it belongs. `named` are those that somebody asked for.
fn sort(
    list: Vec<(PathBuf, bool)>,
    skip: &dyn Fn(&Path) -> bool,
    read: &(dyn Fn(&Path) -> Result<String, String> + Sync),
    out: &mut Found,
) -> Result<(), String> {
    let list = list.into_iter().map(|(p, named)| (clean(&p), named));
    let mut seen = HashSet::new();
    let mut open = Vec::new();
    for (path, named) in list {
        let name = files::display(&path);
        let ends = |list: &[&str]| list.iter().any(|e| name.ends_with(e));
        let wanted = ends(&[".css"]) || ends(&MARKUP);
        let mut leave = |why: &str| *out.skipped.entry(why.into()).or_default() += 1;
        if !wanted {
            if let Some(kind) = OTHERS.iter().find(|e| name.ends_with(**e)) {
                leave(&format!("`{kind}`: name the CSS it compiles to"));
            } else if let Some(kind) = PAGES.iter().find(|e| name.ends_with(**e)) {
                leave(&format!("`{kind}`: no support for pages in this language"));
            }
            continue;
        }
        if !named && (name.contains(".min.") || name.contains("-min.")) {
            leave("minified");
            continue;
        }
        if skip(&path) {
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        if name.ends_with(".ubis.css") {
            out.extended.push(path);
            continue;
        }
        open.push((path, name, named));
    }
    let texts = files::each(&open, |(path, ..)| read(path));
    for ((_, name, named), text) in open.into_iter().zip(texts) {
        let text = match text {
            Ok(text) => text,
            Err(e) if named => return Err(e),
            Err(_) => {
                let why = "not readable as text, or larger than 32 MiB";
                *out.skipped.entry(why.into()).or_default() += 1;
                continue;
            }
        };
        let template = ["<%", "{%", "{{", "<?php"].iter().any(|m| text.contains(m));
        let source = Source { path: name, text };
        if template && !named && source.path.ends_with(".css") {
            *out.skipped
                .entry("`.css` that a template language fills in".into())
                .or_default() += 1;
        } else if source.path.ends_with(".css") {
            out.css.push(source);
        } else {
            out.markup.push(source);
        }
    }
    Ok(())
}

/// Is this directory in a repository?
pub(crate) fn in_git(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--git-dir"], "").is_ok()
}

/// The files that git knows, or would add. `None` without git.
fn tracked(dir: &Path) -> Option<Vec<PathBuf>> {
    // Nothing that the repository configures may run.
    let out = Command::new("git")
        .args(["-c", "core.fsmonitor=false", "-C"])
        .arg(dir)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8(out.stdout).ok()?;
    let mut list: Vec<PathBuf> = text
        .split('\0')
        .filter(|n| !n.is_empty() && !n.split('/').any(|d| d == "node_modules"))
        .map(|n| dir.join(n))
        .collect();
    // Not what is deleted, nor a link that could lead anywhere.
    let file = |p: &PathBuf| p.symlink_metadata().is_ok_and(|m| m.is_file());
    let mut there = files::each(&list, file).into_iter();
    list.retain(|_| there.next() == Some(true));
    list.sort();
    Some(list)
}

/// A repository as it was. Nothing is checked out.
struct Repository {
    root: PathBuf,
    /// Contents by name from the root. `None` if it was not text.
    then: HashMap<String, Option<String>>,
    /// The names that git knows now, or would add.
    now: HashSet<String>,
}

/// The project as it was.
pub(crate) struct Past {
    pub found: Found,
    here: PathBuf,
    repositories: Vec<Repository>,
}

/// What [`discover`] would have found at the last commit that `reference` and
/// the present one have in common. What git ignores has no past: it is taken
/// as it is now.
pub(crate) fn past(paths: &[PathBuf], skip: &[PathBuf], reference: &str) -> Result<Past, String> {
    let mut out = Past {
        found: Found::default(),
        here: std::env::current_dir().map_err(|e| e.to_string())?,
        repositories: Vec::new(),
    };
    // Below which directories of each repository.
    let mut places: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    let mut seen: HashMap<PathBuf, (PathBuf, String)> = HashMap::new();
    let mut wanted = Vec::new();
    for p in paths {
        let named = p.is_file();
        let dir = match p.parent() {
            _ if !named => p.as_path(),
            Some(d) if !d.as_os_str().is_empty() => d,
            _ => Path::new("."),
        };
        let (root, prefix) = match seen.get(dir) {
            Some(known) => known.clone(),
            None => {
                let place = out.place(dir)?;
                seen.insert(dir.to_path_buf(), place.clone());
                place
            }
        };
        places
            .entry(root.clone())
            .or_default()
            .insert(prefix.clone());
        wanted.push((p, named, root, prefix));
    }
    for (root, prefixes) in places {
        out.repositories
            .push(Repository::read(root, &prefixes, reference)?);
    }

    // What git does not know, and then what it knew.
    let mut list = listed(paths, &mut Found::default())?;
    list.retain(|(p, _)| out.text(&files::display(p)).is_none());
    for (p, named, root, prefix) in wanted {
        if named {
            if let Some(Some(_)) = out.text(&files::display(p)) {
                list.push((p.clone(), true));
            }
            continue;
        }
        let repository = out.repositories.iter().find(|r| r.root == root);
        let mut below: Vec<_> = repository
            .into_iter()
            .flat_map(|r| &r.then)
            .filter(|(_, text)| text.is_some())
            .filter_map(|(name, _)| name.strip_prefix(&prefix))
            .map(|rest| (p.join(rest), false))
            .collect();
        below.sort();
        list.extend(below);
    }
    let read = |p: &Path| match out.text(&files::display(p)) {
        Some(text) => text.ok_or_else(|| "not text".to_string()),
        None => files::read(p),
    };
    let mut found = Found::default();
    sort(list, &below(skip), &read, &mut found)?;
    out.found = found;
    Ok(out)
}

impl Past {
    /// The text of a file then. `Some(None)` if there was none, and `None` if
    /// git does not know the file.
    pub fn text(&self, path: &str) -> Option<Option<String>> {
        let full = clean(&self.here.join(path));
        // The innermost, as one can be inside another.
        let inside = |r: &&Repository| full.starts_with(&r.root);
        let depth = |r: &&Repository| r.root.components().count();
        let r = self.repositories.iter().filter(inside).max_by_key(depth)?;
        let name = files::display(full.strip_prefix(&r.root).ok()?);
        let gone = || r.now.contains(&name).then_some(None);
        r.then.get(&name).cloned().or_else(gone)
    }

    /// The root of the repository of a directory, and the way from there.
    fn place(&self, dir: &Path) -> Result<(PathBuf, String), String> {
        let shown = files::display(dir);
        let answer = git(dir, &["rev-parse", "--show-prefix"], "")
            .map_err(|_| format!("{shown}: not in a git repository"))?;
        let prefix = String::from_utf8_lossy(&answer)
            .trim_end_matches(['\r', '\n'])
            .to_string();
        let mut root = clean(&self.here.join(dir));
        if !root.ends_with(&prefix) {
            return Err(format!("{shown}: a link to another place; name that one"));
        }
        for _ in Path::new(&prefix).components() {
            root.pop();
        }
        Ok((root, prefix))
    }
}

impl Repository {
    /// All stylesheets, which can be imported from anywhere, and the markup
    /// in these directories.
    fn read(root: PathBuf, dirs: &BTreeSet<String>, reference: &str) -> Result<Self, String> {
        let commit = commit(&root, reference)?;
        let tree = git(&root, &["ls-tree", "-r", "-z", "-l", &commit], "")?;
        let mut ids = String::new();
        let mut names = Vec::new();
        let mut then = HashMap::new();
        for entry in tree.split(|b| *b == 0) {
            let Some((about, name)) = std::str::from_utf8(entry)
                .ok()
                .and_then(|e| e.split_once('\t'))
            else {
                continue;
            };
            let about: Vec<&str> = about.split_whitespace().collect();
            // Not links, nor other repositories.
            let [mode, "blob", id, size] = about[..] else {
                continue;
            };
            let markup = || {
                MARKUP.iter().any(|e| name.ends_with(e)) && dirs.iter().any(|d| name.starts_with(d))
            };
            let foreign = mode == "120000" || name.split('/').any(|d| d == "node_modules");
            if foreign || !(name.ends_with(".css") || markup()) {
                continue;
            }
            if size.parse::<u64>().is_ok_and(|n| n <= files::MAX_BYTES) {
                ids.push_str(id);
                ids.push('\n');
                names.push(name.to_string());
            } else {
                then.insert(name.to_string(), None);
            }
        }
        let answer = git(&root, &["cat-file", "--batch"], &ids)?;
        let mut rest = &answer[..];
        for name in names {
            let bytes = blob(&mut rest).ok_or("git gave an unexpected answer")?;
            let text = std::str::from_utf8(bytes).ok();
            let text = text.map(|t| t.strip_prefix('\u{feff}').unwrap_or(t).to_string());
            then.insert(name, text);
        }
        let now = tracked(&root).unwrap_or_default();
        let name = |p: PathBuf| p.strip_prefix(&root).ok().map(files::display);
        let now = now.into_iter().filter_map(name).collect();
        Ok(Repository { root, then, now })
    }
}

/// Where the present commit and another one part.
fn commit(dir: &Path, reference: &str) -> Result<String, String> {
    let wrong = |_| format!("`{reference}` is not a commit that git knows here");
    let name = format!("{reference}^{{commit}}");
    let args = [
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &name,
    ];
    let text = |b: Vec<u8>| String::from_utf8_lossy(&b).trim().to_string();
    let id = text(git(dir, &args, "").map_err(wrong)?);
    // Without a common one, as in a clone without its history, the other.
    let base = git(dir, &["merge-base", &id, "HEAD"], "").map(text);
    Ok(base.ok().filter(|b| !b.is_empty()).unwrap_or(id))
}

/// The next answer of `git cat-file --batch`: a line about it, and the content.
fn blob<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let end = rest.iter().position(|b| *b == b'\n')?;
    let line = std::str::from_utf8(&rest[..end]).ok()?;
    let size: usize = line.rsplit(' ').next()?.parse().ok()?;
    let text = rest.get(end + 1..end + 1 + size)?;
    *rest = rest.get(end + 2 + size..)?;
    Some(text)
}

fn git(dir: &Path, args: &[&str], input: &str) -> Result<Vec<u8>, String> {
    let fail = |e: std::io::Error| format!("git: {e}");
    let mut child = Command::new("git")
        // Nothing that the repository configures may run.
        .args(["--literal-pathspecs", "-c", "core.fsmonitor=false", "-C"])
        .arg(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(fail)?;
    let stdin = child.stdin.take();
    let out = std::thread::scope(|s| {
        // At the same time, because git answers before it has read all.
        s.spawn(move || stdin.map(|mut i| i.write_all(input.as_bytes())));
        child.wait_with_output()
    });
    let out = out.map_err(fail)?;
    let ok = out.status.success();
    ok.then_some(out.stdout)
        .ok_or_else(|| format!("`git {}` failed", args.join(" ")))
}
