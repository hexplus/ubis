//! Following `@import` to other stylesheets.

use crate::diagnostic::Source;
use std::collections::{BTreeMap, HashMap};
use ubis_syntax::{Item, Kind, Sheet, lex, normalize, parse};

/// More files than any site has, so that a loop of names ends.
const MAX_FILES: usize = 1000;

/// Stylesheets, and what they import from each other.
pub struct Linked {
    /// First those that the page loads, then what these import.
    pub sources: Vec<Source>,
    pub sheets: Vec<Sheet>,
    /// Those that the page loads, in order.
    pub roots: Vec<usize>,
    /// From a source and where in it an `@import` starts to another source.
    pub links: BTreeMap<(usize, usize), usize>,
}

/// Read what `roots` import. `read` gets the path of a file and an address in
/// it; `None` for what cannot be read, which is then said to be missing.
pub fn link(roots: Vec<Source>, read: &dyn Fn(&str, &str) -> Option<Source>) -> Linked {
    let mut at: HashMap<String, usize> = HashMap::new();
    for (i, s) in roots.iter().enumerate() {
        at.entry(s.path.clone()).or_insert(i);
    }
    let mut out = Linked {
        roots: (0..roots.len()).collect(),
        sources: roots,
        sheets: Vec::new(),
        links: BTreeMap::new(),
    };
    while let Some(source) = out.sources.get(out.sheets.len()) {
        let sheet = parse(&source.text);
        let mut found = Vec::new();
        for item in &sheet.items {
            let Item::At(r) = item else { continue };
            if r.name != "import" || r.body.is_some() {
                continue;
            }
            let import = Import::read(r.prelude.of(&source.text));
            let new = import.and_then(|i| read(&source.path, &i.url));
            found.extend(new.map(|n| (r.span.start, n)));
        }
        let from = out.sheets.len();
        out.sheets.push(sheet);
        for (start, new) in found {
            let to = match at.get(&new.path) {
                Some(i) => *i,
                None if out.sources.len() >= MAX_FILES => continue,
                None => {
                    at.insert(new.path.clone(), out.sources.len());
                    out.sources.push(new);
                    out.sources.len() - 1
                }
            };
            out.links.insert((from, start), to);
        }
    }
    out
}

impl Linked {
    /// Files that were found, and not asked for by name, are not loaded by the
    /// page if another one imports them.
    pub fn only_imported(&mut self, found: &dyn Fn(&str) -> bool) {
        let of = |i: &usize| {
            let mut links = self.links.iter();
            found(&self.sources[*i].path) && links.any(|((from, _), to)| to == i && from != i)
        };
        let left: Vec<usize> = self.roots.iter().copied().filter(|i| !of(i)).collect();
        // Files that only import each other: any could be the first.
        if !left.is_empty() {
            self.roots = left;
        }
    }
}

/// `@import "url" layer(name) supports(condition) media`.
#[derive(Debug, PartialEq)]
pub(crate) struct Import {
    pub url: String,
    /// `Some("")` for a layer without a name.
    pub layer: Option<String>,
    pub supports: Option<String>,
    pub media: String,
}

impl Import {
    /// `None` if browsers find no address in it.
    pub fn read(prelude: &str) -> Option<Import> {
        let tokens = lex(prelude).tokens;
        let blank = |k: &Kind| matches!(k, Kind::Whitespace | Kind::Comment);
        let next = |mut i: usize| {
            while tokens.get(i).is_some_and(|t| blank(&t.kind)) {
                i += 1;
            }
            i
        };
        // After the parenthesis that closes the function at `i`.
        let after = |i: usize| {
            let mut depth = 0;
            for (k, t) in tokens.iter().enumerate().skip(i) {
                match t.kind {
                    Kind::Open(_) | Kind::Function(_) => depth += 1,
                    Kind::Close(_) => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    return k + 1;
                }
            }
            tokens.len()
        };
        let inside = |i: usize, end: usize| {
            let to = tokens.get(end - 1).map_or(prelude.len(), |t| t.span.start);
            prelude.get(tokens[i].span.end..to).unwrap_or("").trim()
        };
        let mut i = next(0);
        let url = match &tokens.get(i)?.kind {
            Kind::String(u) | Kind::Url(u) => {
                i += 1;
                u.clone()
            }
            Kind::Function(f) if f.eq_ignore_ascii_case("url") => {
                let Some(Kind::String(u)) = tokens.get(next(i + 1)).map(|t| &t.kind) else {
                    return None;
                };
                i = after(i);
                u.clone()
            }
            _ => return None,
        };
        i = next(i);
        let mut import = Import {
            url,
            layer: None,
            supports: None,
            media: String::new(),
        };
        match tokens.get(i).map(|t| &t.kind) {
            Some(Kind::Ident(l)) if l.eq_ignore_ascii_case("layer") => {
                import.layer = Some(String::new());
                i = next(i + 1);
            }
            Some(Kind::Function(l)) if l.eq_ignore_ascii_case("layer") => {
                let end = after(i);
                let name = inside(i, end);
                // Anything else is read as a media query, which never applies.
                if layer_name(name) {
                    import.layer = Some(name.to_string());
                    i = next(end);
                }
            }
            _ => {}
        }
        if let Some(Kind::Function(f)) = tokens.get(i).map(|t| &t.kind)
            && f.eq_ignore_ascii_case("supports")
        {
            let end = after(i);
            import.supports = Some(format!("({})", inside(i, end)));
            i = next(end);
        }
        if let Some(t) = tokens.get(i) {
            import.media = prelude[t.span.start..].trim().to_string();
        }
        Some(import)
    }

    /// What is around the styles that it brings.
    pub fn around(&self) -> String {
        let mut out = String::new();
        if !self.media.is_empty() {
            out += &format!("@media {} {{ ", normalize(&self.media));
        }
        if let Some(test) = &self.supports {
            out += &format!("@supports {} {{ ", normalize(test));
        }
        if let Some(name) = &self.layer {
            out += &format!("@layer {name} {{ ");
        }
        out
    }
}

/// `base` or `base.reset`.
fn layer_name(name: &str) -> bool {
    let part = |p: &str| {
        p.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    };
    name.split('.').all(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preludes() {
        let show = |text: &str| {
            Import::read(text).map(|i| {
                let layer = i.layer.map_or("-".to_string(), |l| format!("[{l}]"));
                let supports = i.supports.unwrap_or("-".into());
                format!("{} {layer} {supports} {}", i.url, i.media)
            })
        };
        for (text, want) in [
            ("'a.css'", "a.css - - "),
            ("url(a.css) screen, print", "a.css - - screen, print"),
            ("URL( \"a.css\" ) layer", "a.css [] - "),
            (
                "'a' LAYER( q.r )/**/ (width > 1px)",
                "a [q.r] - (width > 1px)",
            ),
            (
                "'a'layer(q) supports(display: grid) print",
                "a [q] (display: grid) print",
            ),
            ("'a' supports(not (a: b))", "a - (not (a: b)) "),
            // Not layers, but media queries that no browser understands.
            ("'a' layer()", "a - - layer()"),
            ("'a' layer (q)", "a [] - (q)"),
            ("'a' layer(q r)", "a - - layer(q r)"),
            ("'a' screen layer(q)", "a - - screen layer(q)"),
            ("'a' layer(", "a - - layer("),
            ("'a' supports(", "a - () "),
        ] {
            assert_eq!(show(text).as_deref(), Some(want), "{text}");
        }
        for text in ["", "a.css", "src('a')", "layer('a')"] {
            assert_eq!(show(text), None, "{text}");
        }
    }

    #[test]
    fn files_are_read_once() {
        let source = |path: &str, text: &str| Source {
            path: path.into(),
            text: text.into(),
        };
        let read = |from: &str, url: &str| match url {
            "b" => Some(source("b", "@import 'a'; @import 'c'; @import 'c';")),
            "c" => Some(source("c", &format!("/* {from} */ @import 'x';"))),
            "a" => Some(source("a", "")),
            _ => None,
        };
        let l = link(vec![source("a", "@import 'b'; @import 'b' {}")], &read);
        let paths: Vec<_> = l.sources.iter().map(|s| s.path.as_str()).collect();
        assert_eq!((paths, l.roots), (vec!["a", "b", "c"], vec![0]));
        assert_eq!(l.links.values().copied().collect::<Vec<_>>(), [1, 0, 2, 2]);
    }
}
