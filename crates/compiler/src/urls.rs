//! Keep relative `url()`s pointing at the same file when CSS moves.

use std::path::{Component, Path, PathBuf};
use ubis_syntax::{Kind, Span, lex};

/// Where each reference in `text` must point after moving from `from` to
/// `to`: replacements as (span in `text`, new source).
pub fn rebase(text: &str, from: &Path, to: &Path) -> Vec<(Span, String)> {
    let tokens = lex(text).tokens;
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let hit = match &tokens[i].kind {
            Kind::Url(u) => Some((u, tokens[i].span)),
            Kind::Function(f) if f.eq_ignore_ascii_case("url") => {
                let mut k = i + 1;
                while k < tokens.len() && matches!(tokens[k].kind, Kind::Whitespace) {
                    k += 1;
                }
                match tokens.get(k).map(|t| &t.kind) {
                    Some(Kind::String(u)) => (k..tokens.len())
                        .find(|c| tokens[*c].kind == Kind::Close(')'))
                        .map(|c| (u, Span::new(tokens[i].span.start, tokens[c].span.end))),
                    _ => None,
                }
            }
            // `@import "x"` takes a bare string.
            Kind::AtKeyword(k) if k.eq_ignore_ascii_case("import") => {
                match tokens.get(i + 1..i + 3) {
                    Some([w, s]) if w.kind == Kind::Whitespace => match &s.kind {
                        Kind::String(u) => Some((u, s.span)),
                        _ => None,
                    },
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((url, span)) = hit
            && is_relative(url)
        {
            let mut quoted = String::new();
            for c in moved(url, from, to).chars() {
                match c {
                    '"' | '\\' => quoted.extend(['\\', c]),
                    // A line break would end the string.
                    c if c.is_control() => quoted += &format!("\\{:x} ", c as u32),
                    c => quoted.push(c),
                }
            }
            out.push((span, format!("url(\"{quoted}\")")));
        }
        i += 1;
    }
    out
}

fn is_relative(url: &str) -> bool {
    let scheme = url.find(':').is_some_and(|c| {
        url[..c]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    !(url.is_empty() || url.starts_with(['/', '#', '?']) || scheme)
}

fn moved(url: &str, from: &Path, to: &Path) -> String {
    let cut = url.find(['?', '#']).unwrap_or(url.len());
    let out = relative(&from.join(&url[..cut]), to);
    if out.starts_with("..") {
        out + &url[cut..]
    } else {
        format!("./{out}{}", &url[cut..])
    }
}

/// Path of `file` as seen from directory `dir`, with forward slashes.
/// Purely lexical apart from the current directory.
pub fn relative(file: &Path, dir: &Path) -> String {
    let full = |p: &Path| clean(&std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let (t, o) = (full(file), full(dir));
    let (t, o): (Vec<_>, Vec<_>) = (t.components().collect(), o.components().collect());
    let common = t.iter().zip(&o).take_while(|(a, b)| a == b).count();
    let mut parts = vec!["..".to_string(); o.len() - common];
    parts.extend(
        t[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// Resolve `.` and `..` without touching the file system.
pub fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebases_only_relative_references() {
        let r = |t: &str| {
            rebase(t, Path::new("/p/src/styles"), Path::new("/p/generated"))
                .into_iter()
                .map(|r| r.1)
                .collect::<Vec<_>>()
        };
        assert_eq!(r("url(img/a.png)"), ["url(\"../src/styles/img/a.png\")"]);
        assert_eq!(r("url( '../b.svg?x#y' )"), ["url(\"../src/b.svg?x#y\")"]);
        assert_eq!(
            r("@import \"c.css\" screen;"),
            ["url(\"../src/styles/c.css\")"]
        );
        assert_eq!(r("url(../../generated/d.png)"), ["url(\"./d.png\")"]);
        assert_eq!(
            r("url('a\\a b\\\"c')"),
            ["url(\"../src/styles/a\\a b\\\"c\")"]
        );
        for t in [
            "url(#id)",
            "url(data:x,y)",
            "url(https://e/x)",
            "url(//e/x)",
            "url(/x)",
            "url('')",
        ] {
            assert!(r(t).is_empty(), "{t}");
        }
    }
}
