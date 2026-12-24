use std::fs;
use std::path::{Path, PathBuf};
use ubis_analysis::Source;

/// Generous for a stylesheet; keeps a wrong path from exhausting memory.
pub(crate) const MAX_BYTES: u64 = 32 * 1024 * 1024;

pub fn display(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

pub fn read(path: &Path) -> Result<String, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", display(path));
    let size = fs::metadata(path).map_err(|e| fail(&e))?.len();
    if size > MAX_BYTES {
        return Err(fail(&"larger than 32 MiB"));
    }
    let text = fs::read_to_string(path).map_err(|e| fail(&e))?;
    Ok(text
        .strip_prefix('\u{feff}')
        .map(str::to_string)
        .unwrap_or(text))
}

/// Every file of this name below a directory, except in build output that
/// says so and in dependencies.
pub fn find(dir: &Path, name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    // Enough for a large workspace; a home directory must not take forever.
    let mut left = 20_000;
    while let Some(dir) = open.pop() {
        if left == 0 {
            break;
        }
        left -= 1;
        if dir.join("CACHEDIR.TAG").exists() {
            continue;
        }
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let file = e.file_name().to_string_lossy().into_owned();
            if kind.is_dir() && file != "node_modules" && !file.starts_with('.') {
                open.push(e.path());
            } else if kind.is_file() && file == name {
                out.push(e.path());
            }
        }
    }
    out.sort();
    out
}

/// Files as given; directories recursively in name order, so the result does
/// not depend on the file system.
pub fn read_all(paths: &[PathBuf], suffixes: &[&str]) -> Result<Vec<Source>, String> {
    read_all_or(paths, suffixes, &|_| None)
}

/// The same, where `unsaved` has another text for some files.
pub fn read_all_or(
    paths: &[PathBuf],
    suffixes: &[&str],
    unsaved: &dyn Fn(&Path) -> Option<String>,
) -> Result<Vec<Source>, String> {
    let mut found = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk(p, suffixes, &mut found)?;
        } else {
            found.push(p.clone());
        }
    }
    let mut out: Vec<Source> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for p in found {
        let path = display(&p);
        if seen.insert(path.clone()) {
            let text = unsaved(&p).map_or_else(|| read(&p), Ok)?;
            out.push(Source { path, text });
        }
    }
    Ok(out)
}

/// Every text file, for a search. Not our own files, nor what is in `skip`.
pub fn read_text(paths: &[PathBuf], skip: &Path) -> Result<Vec<Source>, String> {
    let mut found = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk(p, &[""], &mut found)?;
        } else {
            found.push(p.clone());
        }
    }
    let skip = skip.canonicalize().ok();
    let mut out = Vec::new();
    for p in found {
        let path = display(&p);
        let ours = path.ends_with(".ubis.css") || path.ends_with("ubis.config.json");
        let inside = || {
            let full = p.canonicalize().ok();
            full.zip(skip.as_ref())
                .is_some_and(|(p, s)| p.starts_with(s))
        };
        if ours || inside() {
            continue;
        }
        let bytes = fs::read(&p).map_err(|e| format!("{path}: {e}"))?;
        // As git does it: text has no zero bytes.
        if !bytes.iter().take(8000).any(|b| *b == 0) {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            out.push(Source { path, text });
        }
    }
    Ok(out)
}

/// What identifies an existing file, however its path is spelled.
pub fn identity(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

/// Do two paths name the same existing file, however they are spelled?
pub fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

pub(crate) fn walk(dir: &Path, suffixes: &[&str], out: &mut Vec<PathBuf>) -> Result<(), String> {
    let list = fs::read_dir(dir).map_err(|e| format!("{}: {e}", display(dir)))?;
    let mut entries: Vec<_> = list.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        // `file_type` does not follow links, so a link cannot lead outside
        // the directory or into a loop.
        let Ok(kind) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if kind.is_dir() && name != "node_modules" && !name.starts_with('.') {
            walk(&e.path(), suffixes, out)?;
        } else if kind.is_file() && suffixes.iter().any(|s| name.ends_with(s)) {
            out.push(e.path());
        }
    }
    Ok(())
}

/// The stylesheet that an `@import` in the file `from` names. `None` for web
/// addresses, for paths from the root of a site, and for what is not there.
pub fn imported(from: &str, url: &str) -> Option<Source> {
    imported_or(from, url, &|_| None)
}

/// The same, where `other` has the text of some files, or says with `None`
/// inside that there is no such file.
pub fn imported_or(
    from: &str,
    url: &str,
    other: &dyn Fn(&str) -> Option<Option<String>>,
) -> Option<Source> {
    let url = url.split(['?', '#']).next().unwrap_or(url);
    // Nothing else is a stylesheet, and a finding can show lines of it.
    let css = url.to_ascii_lowercase().ends_with(".css");
    if !css || url.starts_with(['/', '\\']) || url.contains(':') {
        return None;
    }
    let dir = Path::new(from).parent().unwrap_or(Path::new(""));
    let path = ubis_compiler::clean(&dir.join(url));
    let name = display(&path);
    let text = match other(&name) {
        Some(text) => text?,
        None => path.is_file().then(|| read(&path).ok())??,
    };
    Some(Source { path: name, text })
}

/// Write to a neighbouring file and rename, so readers never see half a file.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", display(path));
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(fail)?;
    }
    if fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(()); // do not wake up file watchers for nothing
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    fs::write(&temp, text).map_err(fail)?;
    fs::rename(&temp, path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        fail(e)
    })
}
