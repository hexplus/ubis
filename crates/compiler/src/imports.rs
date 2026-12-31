//! `@import "other.ubis.css";` brings a file into the compilation, before the
//! one that asks for it. Every file is read once, however often it is imported.

use crate::urls::clean;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use ubis_analysis::{Diagnostic, Severity, Source};
use ubis_syntax::{AtRule, Item, Kind, Sheet, Span, parse};

const SUFFIX: &str = ".ubis.css";

/// What an `@import` of one of our files refers to, and whether anything,
/// such as a media query, follows. `None` for other imports.
pub fn target(sheet: &Sheet, rule: &AtRule) -> Option<(String, bool)> {
    if rule.name != "import" {
        return None;
    }
    let mut tokens = sheet.tokens[rule.prelude_tokens.clone()]
        .iter()
        .map(|t| &t.kind)
        .filter(|k| !matches!(k, Kind::Whitespace | Kind::Comment));
    let url = match tokens.next()? {
        Kind::String(u) | Kind::Url(u) => u.clone(),
        Kind::Function(f) if f.eq_ignore_ascii_case("url") => {
            let Some(Kind::String(u)) = tokens.next() else {
                return None;
            };
            tokens.next();
            u.clone()
        }
        _ => return None,
    };
    let more = tokens.next().is_some();
    url.ends_with(SUFFIX).then_some((url, more))
}

fn imports(s: &Source) -> Vec<(PathBuf, Span)> {
    if !s.text.contains(SUFFIX) {
        return Vec::new();
    }
    let sheet = parse(&s.text);
    let dir = Path::new(&s.path).parent().unwrap_or(Path::new(""));
    sheet
        .items
        .iter()
        .filter_map(|i| match i {
            Item::At(r) => target(&sheet, r).map(|(url, _)| (clean(&dir.join(url)), r.span)),
            _ => None,
        })
        .collect()
}

fn key(path: &Path) -> PathBuf {
    clean(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Add what the files import, and put every file after what it imports.
/// Otherwise the order stays. What `read` refuses is left out, and reported
/// by [`check`].
pub fn load(roots: Vec<Source>, read: &dyn Fn(&Path) -> Option<Source>) -> Vec<Source> {
    let mut at: HashMap<PathBuf, usize> = HashMap::new();
    let mut files: Vec<Option<Source>> = Vec::new();
    let mut edges: Vec<Vec<(PathBuf, Span)>> = Vec::new();
    let mut stack = Vec::new();
    for s in roots {
        at.insert(key(Path::new(&s.path)), files.len());
        stack.push((files.len(), 0));
        edges.push(imports(&s));
        files.push(Some(s));
    }
    // Depth first, with (file, next import) on the stack; the first root on top.
    stack.reverse();
    let mut entered = vec![false; files.len()];
    let mut out = Vec::new();
    while let Some((file, next)) = stack.pop() {
        if next == 0 && std::mem::replace(&mut entered[file], true) {
            continue;
        }
        let Some((path, _)) = edges[file].get(next) else {
            out.extend(files[file].take());
            continue;
        };
        let path = path.clone();
        stack.push((file, next + 1));
        let found = at.get(&key(&path)).copied().or_else(|| {
            let s = read(&path)?;
            at.insert(key(&path), files.len());
            edges.push(imports(&s));
            files.push(Some(s));
            entered.push(false);
            Some(files.len() - 1)
        });
        stack.extend(found.map(|f| (f, 0)));
    }
    out
}

/// Every import must be among the sources, and none may lead back to itself.
pub fn check(sources: &[Source], out: &mut Vec<Diagnostic>) {
    let at: HashMap<PathBuf, usize> = sources
        .iter()
        .enumerate()
        .map(|(i, s)| (key(Path::new(&s.path)), i))
        .collect();
    let mut edges: Vec<Vec<(usize, Span)>> = Vec::new();
    for (i, s) in sources.iter().enumerate() {
        let mut found = Vec::new();
        for (path, span) in imports(s) {
            match at.get(&key(&path)) {
                Some(&t) => found.push((t, span)),
                None => out.push(
                    Diagnostic::new(
                        "UB1111",
                        Severity::Error,
                        "the imported file was not read",
                        i,
                        span,
                    )
                    .help(
                        "check the path, which is relative to this file. A file outside the \
                         project directory must be listed in `input`",
                    ),
                ),
            }
        }
        edges.push(found);
    }
    // 1: on the path from the start, 2: done.
    let mut state = vec![0u8; sources.len()];
    for start in 0..sources.len() {
        let mut stack = vec![(start, 0)];
        while let Some((file, next)) = stack.pop() {
            if next == 0 {
                if state[file] == 2 {
                    continue;
                }
                state[file] = 1;
            }
            let Some(&(to, span)) = edges[file].get(next) else {
                state[file] = 2;
                continue;
            };
            stack.push((file, next + 1));
            match state[to] {
                0 => stack.push((to, 0)),
                1 => out.push(
                    Diagnostic::new(
                        "UB1112",
                        Severity::Error,
                        "this import leads back to the file itself",
                        file,
                        span,
                    )
                    .note("what an import brings comes before the file, so there is no order for this")
                    .help("move what both files need to a third one"),
                ),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(path: &str, text: &str) -> Source {
        Source {
            path: path.into(),
            text: text.into(),
        }
    }

    #[test]
    fn imported_files_come_first_and_once() {
        let read = |p: &Path| {
            let path = p.to_string_lossy().replace('\\', "/");
            let text = match path.as_str() {
                "x/shared.ubis.css" => "@import url('tokens.ubis.css');",
                "x/tokens.ubis.css" => "",
                _ => return None,
            };
            Some(source(&path, text))
        };
        let roots = vec![
            source(
                "a/a.ubis.css",
                "@import \"b.ubis.css\"; @import \"../x/shared.ubis.css\";",
            ),
            source(
                "a/b.ubis.css",
                "@import url(../x/tokens.ubis.css); @import 'x.css';",
            ),
            source("a/c.ubis.css", "@import './gone.ubis.css';"),
        ];
        let files = load(roots, &read);
        let order: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            order,
            [
                "x/tokens.ubis.css",
                "a/b.ubis.css",
                "x/shared.ubis.css",
                "a/a.ubis.css",
                "a/c.ubis.css"
            ]
        );
        let mut out = Vec::new();
        check(&files, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].code, out[0].labels[0].source), ("UB1111", 4));
    }

    #[test]
    fn cycles_end_and_are_reported() {
        let roots = vec![
            source("a.ubis.css", "@import 'b.ubis.css';"),
            source("b.ubis.css", "@import 'c.ubis.css';"),
            source("c.ubis.css", "@import 'a.ubis.css'; @import 'c.ubis.css';"),
        ];
        let files = load(roots, &|_| None);
        assert_eq!(files.len(), 3);
        let mut out = Vec::new();
        check(&files, &mut out);
        assert_eq!(
            out.iter().map(|d| d.code).collect::<Vec<_>>(),
            ["UB1112"; 2]
        );
    }
}
