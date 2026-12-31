//! Reading source maps, version 3: where a compiler took generated CSS from.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use ubis_syntax::{Kind, LineIndex, lex};

/// A place in the file that somebody wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub file: String,
    /// 1-based, as in the rest of the output.
    pub line: usize,
    /// `None` if the map only leads to something before it, such as the
    /// beginning of the rule.
    pub column: Option<usize>,
    /// The text of the line, if the file can be read.
    pub text: Option<String>,
}

impl Origin {
    pub fn to_json(&self) -> Value {
        json!({ "file": self.file, "line": self.line, "column": self.column, "text": self.text })
    }
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.column {
            Some(c) => write!(f, "{}:{}:{c}", self.file, self.line),
            None => write!(f, "{}:{}, or below", self.file, self.line),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    /// Counted from 0, in UTF-16 units, as everything here.
    column: usize,
    /// Which source, line and column. `None` for what a tool added.
    from: Option<(usize, usize, usize)>,
}

#[derive(Debug, Default)]
pub struct Map {
    /// By line of the generated file, and in order of the columns.
    lines: BTreeMap<usize, Vec<Segment>>,
    /// Addresses as they were written, with the common root in front.
    pub sources: Vec<String>,
    /// Their text, where the map has it.
    pub contents: Vec<Option<String>>,
}

/// More than any tool nests.
const MAX_SECTIONS: usize = 10_000;

impl Map {
    /// `None` for what is not a source map.
    pub fn parse(text: &str) -> Option<Map> {
        // Some servers put this in front of JSON.
        let text = text.strip_prefix(")]}'").unwrap_or(text);
        let v: Value = serde_json::from_str(text).ok()?;
        let mut out = Map::default();
        match v.get("sections").and_then(Value::as_array) {
            Some(all) => {
                for s in all.iter().take(MAX_SECTIONS) {
                    let at = |key: &str| usize::try_from(s["offset"][key].as_u64()?).ok();
                    out.add(&s["map"], at("line")?, at("column")?)?;
                }
            }
            None => out.add(&v, 0, 0)?,
        }
        Some(out)
    }

    fn add(&mut self, v: &Value, line: usize, column: usize) -> Option<()> {
        if v["version"] != 3 {
            return None;
        }
        let first = self.sources.len();
        let root = v["sourceRoot"].as_str().unwrap_or("");
        let slash = if root.is_empty() || root.ends_with('/') {
            ""
        } else {
            "/"
        };
        for (i, s) in v["sources"].as_array()?.iter().enumerate() {
            let s = s.as_str().unwrap_or("");
            self.sources.push(format!("{root}{slash}{s}"));
            let text = v["sourcesContent"][i].as_str();
            self.contents.push(text.map(str::to_string));
        }
        let count = self.sources.len() - first;
        let mappings = v["mappings"].as_str()?;
        let mut last = [0i64; 4];
        for (i, text) in mappings.split(';').enumerate() {
            last[0] = 0;
            // Every line that is kept has something to say, for `before`.
            if text.bytes().all(|b| b == b',') {
                continue;
            }
            let list = self.lines.entry(line.checked_add(i)?).or_default();
            for part in text.split(',').filter(|p| !p.is_empty()) {
                let fields = numbers(part)?;
                let used = match fields.len() {
                    1 => 1,
                    4 | 5 => 4,
                    _ => return None,
                };
                for (sum, n) in last.iter_mut().zip(&fields[..used]) {
                    *sum = sum.checked_add(*n)?;
                }
                let at = |i: usize| usize::try_from(last[i]).ok();
                let shift = if i == 0 { column } else { 0 };
                let from = if used == 1 {
                    None
                } else {
                    let source = at(1)?;
                    if source >= count {
                        return None;
                    }
                    Some((first + source, at(2)?, at(3)?))
                };
                list.push(Segment {
                    column: at(0)?.checked_add(shift)?,
                    from,
                });
            }
            list.sort_by_key(|s| s.column);
        }
        Some(())
    }

    /// The file begins with a byte order mark, which Sass counts and which is
    /// not part of the text here.
    pub fn after_mark(&mut self) {
        for s in self.lines.get_mut(&0).into_iter().flatten() {
            s.column = s.column.saturating_sub(1);
        }
    }

    /// The last segment at or before a position, and its line. From 0.
    fn before(&self, line: usize, column: usize) -> Option<(usize, Segment)> {
        let (found, list) = self.lines.range(..=line).next_back()?;
        let column = if *found == line { column } else { usize::MAX };
        let after = list.partition_point(|s| s.column <= column);
        let Some(last) = list[..after].last() else {
            // Something at an earlier line, if anything.
            return self.before(line.checked_sub(1)?, usize::MAX);
        };
        // One place can come from several lines: it begins with the first.
        let first = list.partition_point(|s| s.column < last.column);
        Some((*found, list[first]))
    }

    /// The source of the text at a line and column, both from 1.
    pub fn source(&self, line: usize, column: usize) -> Option<usize> {
        let (_, s) = self.before(line - 1, column - 1)?;
        s.from.map(|f| f.0)
    }

    /// Where the text at `offset` came from. `original` is the text of that
    /// source, if there is one.
    pub fn origin(
        &self,
        css: &str,
        lines: &LineIndex,
        offset: usize,
        original: Option<&str>,
    ) -> Option<Origin> {
        let (line, column) = lines.locate(css, offset);
        let (found, s) = self.before(line - 1, column - 1)?;
        let (source, l, c) = s.from?;
        // What is said about one line does not hold for the next, unless the
        // text shows it.
        let same = found == line - 1;
        let mut out = Origin {
            file: self.sources[source].clone(),
            line: l + 1,
            column: (s.column == column - 1).then_some(c + 1),
            text: None,
        };
        let Some(text) = original else {
            return same.then_some(out);
        };
        // A map of an earlier version of the file.
        let begin = position(text, l, c)?;
        // Not every compiler counts columns in the same way, and some only
        // have the beginning of a rule. So the text has to be the same.
        out.column = None;
        let from = position(css, found, s.column)?;
        if from <= offset
            && let Some(at) = follow(&css[from..], offset - from, &text[begin..])
        {
            let (l, c) = ubis_syntax::locate(text, begin + at);
            (out.line, out.column) = (l, Some(c));
        } else if !same {
            return None;
        }
        let shown = text.lines().nth(out.line - 1).unwrap_or("").trim();
        out.text = Some(shown.chars().take(90).collect());
        Some(out)
    }
}

/// The offset of a line and column, both from 0.
fn position(text: &str, line: usize, column: usize) -> Option<usize> {
    let start = match line {
        0 => 0,
        n => text.match_indices('\n').nth(n - 1)?.0 + 1,
    };
    let mut units = 0;
    for (i, c) in text[start..].char_indices() {
        if units >= column || c == '\n' {
            return Some(start + i);
        }
        units += c.len_utf16();
    }
    Some(text.len())
}

/// How much is compared at most.
const FAR: usize = 4096;

/// Both texts begin with the same thing. If they go on with the same tokens
/// until `offset` in the first, the offset of that in the second.
fn follow(made: &str, offset: usize, written: &str) -> Option<usize> {
    if offset > FAR {
        return None;
    }
    let cut = |t: &str, n: usize| (n..t.len()).find(|i| t.is_char_boundary(*i));
    let made = &made[..cut(made, offset + 256).unwrap_or(made.len())];
    let written = &written[..cut(written, 2 * FAR).unwrap_or(written.len())];
    let words = |t: &str| {
        let list = lex(t).tokens;
        let space = |k: &Kind| matches!(k, Kind::Whitespace | Kind::Comment);
        list.into_iter()
            .filter(|t| !space(&t.kind))
            .map(|t| t.span)
            .collect::<Vec<_>>()
    };
    for (a, b) in words(made).into_iter().zip(words(written)) {
        if a.of(made) != b.of(written) {
            return None;
        }
        if a.start == offset {
            return Some(b.start);
        }
    }
    None
}

/// Numbers in base 64 with a variable length, as maps have them.
fn numbers(text: &str) -> Option<Vec<i64>> {
    let mut out = Vec::new();
    let (mut n, mut shift) = (0i64, 0);
    for b in text.bytes() {
        let digit = i64::from(digit(b)?);
        if shift > 30 {
            return None;
        }
        n |= (digit & 31) << shift;
        shift += 5;
        if digit & 32 == 0 {
            out.push(if n & 1 == 1 { -(n >> 1) } else { n >> 1 });
            (n, shift) = (0, 0);
        }
    }
    (shift == 0).then_some(out)
}

fn digit(b: u8) -> Option<u8> {
    Some(match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    })
}

/// The address of the map that a stylesheet names at its end.
pub fn address(css: &str) -> Option<&str> {
    const NAME: &str = "sourceMappingURL=";
    let at = css.rfind(NAME)?;
    let before = css[..at].trim_end();
    if !before.ends_with("/*#") && !before.ends_with("/*@") {
        return None;
    }
    let rest = &css[at + NAME.len()..];
    let end = rest.find("*/")?;
    Some(rest[..end].trim()).filter(|a| !a.is_empty())
}

/// The text of an address that contains it: `data:application/json;base64,…`
pub fn embedded(address: &str) -> Option<String> {
    let (about, text) = address.strip_prefix("data:")?.split_once(',')?;
    let bytes = if about.ends_with(";base64") {
        let mut out = Vec::with_capacity(text.len() / 4 * 3);
        let (mut n, mut bits) = (0u32, 0);
        for b in text.bytes().filter(|b| *b != b'=') {
            n = n << 6 | u32::from(digit(b)?);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((n >> bits & 255) as u8);
            }
        }
        out
    } else {
        unescape(text)
    };
    String::from_utf8(bytes).ok()
}

/// `%20` and the like.
pub fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((b, tail)) = rest.split_first() {
        rest = tail;
        let hex = |b: &u8| (*b as char).to_digit(16);
        let code = match tail {
            [x, y, ..] if *b == b'%' => hex(x).zip(hex(y)).map(|(x, y)| x * 16 + y),
            _ => None,
        };
        match code {
            Some(n) => {
                out.push(n as u8);
                rest = &tail[2..];
            }
            None => out.push(*b),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(map: &str, css: &str, what: &str, written: Option<&str>) -> Option<Origin> {
        let map = Map::parse(map).unwrap();
        let offset = css.find(what).unwrap();
        map.origin(css, &LineIndex::new(css), offset, written)
    }

    #[test]
    fn where_a_declaration_comes_from() {
        // As Sass 2.3 writes it.
        let scss =
            "$c: red;\n@mixin m { colr: $c; }\n.a {\n  .b & { widht: 1px; @include m; }\n}\n";
        let css = ".b .a {\n  widht: 1px;\n  colr: red;\n}\n";
        let map = r#"{"version":3,"sourceRoot":"src","sources":["a.scss"],"names":[],
            "mappings":"AAGE;EAAO;EAFE,MADP"}"#;
        let o = at(map, css, "colr", Some(scss)).unwrap();
        assert_eq!((&*o.file, o.line, o.column), ("src/a.scss", 2, Some(12)));
        assert_eq!(o.text.as_deref(), Some("@mixin m { colr: $c; }"));
        assert_eq!(at(map, css, "widht", None).unwrap().column, Some(10));
        // The file has changed since.
        assert_eq!(at(map, css, "widht", Some(".x{}")), None);
        assert_eq!(at(map, css, "}", None), None);
    }

    #[test]
    fn maps_that_only_know_rules() {
        // As Lightning CSS writes it: one place for each rule.
        let map = r#"{"version":3,"sources":["a.css"],"names":[],"mappings":"AAAA"}"#;
        let css = ".é{colr:red;widht:1px}";
        let text = ".é {\n  /* ; */ colr: red;\n  widht: 1px;\n}";
        let o = at(map, css, "widht", Some(text)).unwrap();
        assert_eq!((o.line, o.column), (3, Some(3)));
        // Another text on the way: the rest is not known.
        let o = at(map, css, "widht", Some(&text.replace("red", "#f00"))).unwrap();
        assert_eq!((o.line, o.column), (1, None));
        let o = at(map, css, "widht", None).unwrap();
        assert_eq!((o.line, o.column, o.text), (1, None, None));
    }

    #[test]
    fn maps_in_parts() {
        let one = r#"{"version":3,"sources":["a"],"names":[],"mappings":"AAAA"}"#;
        let map = format!(
            r#"{{"version":3,"sections":[{{"offset":{{"line":0,"column":0}},"map":{one}}},
            {{"offset":{{"line":0,"column":4}},"map":{}}}]}}"#,
            one.replace("\"a\"", "\"b\"")
        );
        assert_eq!(at(&map, "a{} b{}", "a", None).unwrap().file, "a");
        assert_eq!(at(&map, "a{} b{}", "b", None).unwrap().file, "b");
    }

    #[test]
    fn addresses() {
        let css = "a{}\n/*# sourceMappingURL=a%20b.css.map */\n";
        assert_eq!(address(css), Some("a%20b.css.map"));
        assert_eq!(unescape("a%20b%2%é"), "a b%2%é".as_bytes());
        for no in [
            "",
            "a{b:'sourceMappingURL=x'}",
            "/*# sourceMappingURL=",
            "/*# sourceMappingURL=*/",
        ] {
            assert_eq!(address(no), None, "{no}");
        }
        let data = |a: &str| embedded(a);
        assert_eq!(
            data("data:application/json;base64,eyJhIjoxfQ==").unwrap(),
            "{\"a\":1}"
        );
        assert_eq!(
            data("data:application/json;charset=utf-8;base64,e30").unwrap(),
            "{}"
        );
        assert_eq!(data("data:application/json,%7B%7D").unwrap(), "{}");
        assert_eq!(data("data:application/json;base64,é"), None);
        assert_eq!(data("a.map"), None);
    }

    #[test]
    fn broken_maps() {
        let map =
            |m: &str| format!(r#"{{"version":3,"sources":["a"],"names":[],"mappings":"{m}"}}"#);
        for bad in [
            "AA",
            "é",
            "ACAA",
            "g",
            "gggggggggggggggB",
            "ADAA",
            "AADA",
            "DAAA",
        ] {
            assert!(Map::parse(&map(bad)).is_none(), "{bad}");
        }
        for bad in [
            "",
            "[]",
            "{}",
            r#"{"version":2,"sources":[],"mappings":""}"#,
        ] {
            assert!(Map::parse(bad).is_none(), "{bad}");
        }
        assert!(Map::parse(&map(";;,,A,;")).is_some());
        let far = r#"{"version":3,"sections":[{"offset":{"line":18446744073709551615,"column":0},
            "map":{"version":3,"sources":[],"mappings":";A"}}]}"#;
        assert!(Map::parse(far).is_none());
    }
}
