//! Which files of a project are worth reading, without being told.

use crate::files;
use std::collections::BTreeMap;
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
    let list = list.into_iter().map(|(p, named)| (clean(&p), named));
    let skip: Vec<PathBuf> = skip.iter().filter_map(|s| s.canonicalize().ok()).collect();
    let mut seen = std::collections::HashSet::new();
    for (path, named) in list {
        let name = files::display(&path);
        let ends = |list: &[&str]| list.iter().any(|e| name.ends_with(e));
        let read = ends(&[".css"]) || ends(&MARKUP);
        let mut leave = |why: &str| *out.skipped.entry(why.into()).or_default() += 1;
        if !read {
            if let Some(kind) = OTHERS.iter().find(|e| name.ends_with(**e)) {
                leave(&format!("`{kind}`: name the CSS it compiles to"));
            }
            continue;
        }
        if !named && (name.contains(".min.") || name.contains("-min.")) {
            leave("minified");
            continue;
        }
        if !skip.is_empty()
            && let Ok(full) = path.canonicalize()
            && skip.iter().any(|s| full.starts_with(s))
        {
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        if name.ends_with(".ubis.css") {
            out.extended.push(path);
            continue;
        }
        let text = match files::read(&path) {
            Ok(text) => text,
            Err(e) if named => return Err(e),
            Err(_) => {
                leave("not readable as text, or larger than 32 MiB");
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
    Ok(out)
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
        // Deleted, or a link that could lead anywhere.
        .filter(|p: &PathBuf| p.symlink_metadata().is_ok_and(|m| m.is_file()))
        .collect();
    list.sort();
    Some(list)
}
