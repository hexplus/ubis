//! Preludes of `@media`, `@container` and `@supports` that browsers do not
//! understand. What is in such a rule never applies, without a word.

// A problem is rare, and one for each query.
#![allow(clippy::result_large_err)]

use crate::validity::{Problem, judge_functions};
use crate::validity_data::{CONTAINER, MEDIA, SPECIFIED_FEATURES, UNITS};
use ubis_syntax::{Kind, Span, Token, lex};

/// What a feature takes, as bits in [`MEDIA`].
const NUMBER: u16 = 1;
const LENGTH: u16 = 1 << 1;
const ZERO: u16 = 1 << 2;
const RATIO: u16 = 1 << 3;
const RESOLUTION: u16 = 1 << 4;
/// Can stand without a value.
const ALONE: u16 = 1 << 5;
/// Can be compared with `<`, `>` and `=`.
const RANGE: u16 = 1 << 6;

/// `screen` and those that specifications had before.
const TYPES: [&str; 13] = [
    "all",
    "print",
    "screen",
    "speech",
    "aural",
    "braille",
    "embossed",
    "handheld",
    "projection",
    "tty",
    "tv",
    "3d-glasses",
    "amzn-kf8",
];

/// Parentheses are read up to this depth.
const MAX_DEPTH: usize = 16;

const CODE: &str = "UB0011";

/// If a part is not understood, the rest still counts: `or` can save it.
const PART: &str = "this part is never true, and neither is its opposite";
const WHOLE: &str = "what is in this rule never applies";
/// Inside parentheses, WebKit stops at the end of a complete condition.
const REST: &str = "Safari ignores the rest of these parentheses, and other browsers all of them";

fn part_only(p: Problem) -> Problem {
    let note = p.note.filter(|n| *n == REST).or(Some(PART));
    Problem { note, ..p }
}

type Found = Result<(), Problem>;

struct Reader<'a> {
    at: &'a str,
    src: &'a str,
    /// Where `src` starts in the file.
    first: usize,
}

/// What is wrong with the prelude of the at-rule `at`, which starts at `first`
/// in its file. One problem for each query in a list.
pub fn check(at: &str, prelude: &str, first: usize) -> Vec<Problem> {
    let r = Reader {
        at,
        src: prelude,
        first,
    };
    let tokens: Vec<Token> = lex(prelude)
        .tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    // `0\0` was for an old browser, and nobody writes it by mistake.
    if prelude.contains('\\') {
        return Vec::new();
    }
    // Another tool fills this in: `$bp`, `#{…}`, `@bp`, `<%…%>`.
    let filled = |t: &Token| {
        matches!(
            t.kind,
            Kind::Delim('$' | '#' | '%') | Kind::Open('{') | Kind::AtKeyword(_)
        )
    };
    if tokens.iter().any(filled) {
        return Vec::new();
    }
    let mut out = Vec::new();
    match at {
        "media" => {
            let mut depth = 0;
            let list = tokens.split(|t| {
                match t.kind {
                    Kind::Open(_) | Kind::Function(_) => depth += 1,
                    Kind::Close(_) => depth -= 1,
                    _ => {}
                }
                depth == 0 && t.kind == Kind::Comma
            });
            for query in list.filter(|q| !q.is_empty()) {
                out.extend(r.query(query).err());
            }
        }
        "supports" => out.extend(r.condition(&tokens, true, 0).err()),
        "container" => {
            let named = matches!(tokens.first().map(|t| &t.kind), Some(Kind::Ident(n))
                if !matches!(n.to_ascii_lowercase().as_str(), "not" | "and" | "or"));
            let rest = &tokens[usize::from(named)..];
            // A name alone is newer than the browsers that were tested.
            if !(named && rest.is_empty()) && !rest.iter().any(|t| t.kind == Kind::Comma) {
                out.extend(r.condition(rest, true, 0).err());
            }
        }
        _ => {}
    }
    out
}

fn word(t: Option<&Token>) -> Option<String> {
    match &t?.kind {
        Kind::Ident(w) => Some(w.to_ascii_lowercase()),
        _ => None,
    }
}

/// Index of the token that closes the one at 0.
fn close(tokens: &[Token]) -> usize {
    let mut depth = 0;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            Kind::Open(_) | Kind::Function(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i;
        }
    }
    tokens.len().saturating_sub(1)
}

impl Reader<'_> {
    fn text(&self, t: &[Token]) -> &str {
        match (t.first(), t.last()) {
            (Some(a), Some(b)) => &self.src[a.span.start..b.span.end],
            _ => "",
        }
    }

    /// `certain` if it follows from the grammar.
    fn problem(&self, t: &[Token], certain: bool, message: String) -> Problem {
        let span = match (t.first(), t.last()) {
            (Some(a), Some(b)) => Span::new(a.span.start, b.span.end),
            _ => Span::new(0, self.src.len()),
        };
        Problem {
            code: CODE,
            message,
            certain,
            span: Some(Span::new(self.first + span.start, self.first + span.end)),
            typo: None,
            help: None,
            planned: false,
            note: Some(WHOLE),
            edit: None,
        }
    }

    fn helped(&self, t: &[Token], message: String, help: impl Into<String>) -> Found {
        Err(Problem {
            help: Some(help.into()),
            ..self.problem(t, true, message)
        })
    }

    /// The help is to write something else in the place of `t`.
    fn write(&self, t: &[Token], message: String, text: String) -> Found {
        let mut p = self.problem(t, true, message);
        p.help = Some(format!("write `{text}`"));
        p.edit = p.span.map(|s| (s, text));
        Err(p)
    }

    /// `not screen and (width > 1px)`, or a condition.
    fn query(&self, t: &[Token]) -> Found {
        let first = word(t.first());
        let mut i = 0;
        let begins = match first.as_deref() {
            Some("only") => 1,
            Some("not") if word(t.get(1)).is_some() => 1,
            Some("not") | None => return self.condition(t, true, 0),
            Some(_) => 0,
        };
        i += begins;
        let Some(kind) = word(t.get(i)) else {
            let m = format!("a media type has to follow `{}`", self.text(&t[..i]));
            return self.helped(&t[..i], m, "write `only screen and (...)`, or leave it out");
        };
        if matches!(t.get(i + 1).map(|t| &t.kind), Some(Kind::Colon)) {
            let all = self.text(&t[i..]);
            let m = format!("`{all}` has no parentheses around it");
            return self.write(&t[i..], m, format!("({all})"));
        }
        if matches!(kind.as_str(), "and" | "or" | "not" | "only" | "layer") {
            let m = format!("`{kind}` is not a media type");
            return Err(self.problem(&t[i..=i], true, m));
        }
        if !TYPES.contains(&kind.as_str()) && !kind.starts_with('-') {
            let m = format!("there is no media type `{kind}`");
            return Err(Problem {
                typo: Some((kind, TYPES.to_vec())),
                note: Some("no device is of this type"),
                ..self.problem(&t[i..=i], false, m)
            });
        }
        let rest = &t[i + 1..];
        match rest.first() {
            None => Ok(()),
            Some(_) if word(rest.first()).as_deref() == Some("and") => {
                if matches!(rest.get(1).map(|t| &t.kind), Some(Kind::Ident(w)) if !w.eq_ignore_ascii_case("not"))
                {
                    let tail = self.text(&rest[1..]);
                    let m = format!("`{tail}` has no parentheses around it");
                    return self.write(&rest[1..], m, format!("({tail})"));
                }
                if rest.len() == 1 {
                    let m = "a condition is missing after `and`".to_string();
                    return Err(self.problem(rest, true, m));
                }
                self.condition(&rest[1..], false, 0)
            }
            Some(_) => self.joined(&rest[..1], &format!("`{kind}`")),
        }
    }

    /// Something else than `and` or `or` is between two parts.
    fn joined(&self, t: &[Token], after: &str) -> Found {
        if let Some(Kind::Function(f)) = t.first().map(|t| &t.kind)
            && matches!(f.to_ascii_lowercase().as_str(), "and" | "or" | "not")
        {
            let m = format!("`{f}(` is read as a function");
            let mut found = self.write(&t[..1], m, format!("{f} ("));
            if let Err(p) = &mut found {
                p.help = Some(format!("write a space: `{f} (`"));
            }
            return found;
        }
        let m = format!("`{}` cannot follow {after}", self.text(t));
        self.helped(t, m, "write `and` between two conditions")
    }

    /// Parts with `and` or `or` between them. `any` says whether `or` can be.
    fn condition(&self, t: &[Token], any: bool, depth: usize) -> Found {
        if depth > MAX_DEPTH {
            return Ok(());
        }
        if t.is_empty() {
            return Err(self.problem(t, true, "a condition is missing here".into()));
        }
        let not = word(t.first()).as_deref() == Some("not");
        let mut i = self.part(t, usize::from(not), depth)?;
        let mut between: Option<String> = None;
        while i < t.len() {
            let join = word(t.get(i)).filter(|w| w == "and" || w == "or");
            let Some(join) = join else {
                let found = self.joined(&t[i..=i], "a condition");
                if depth == 0 || self.at == "supports" {
                    return found;
                }
                return found.map_err(|p| Problem {
                    certain: false,
                    note: Some(REST),
                    ..p
                });
            };
            let mixed = between.as_ref().is_some_and(|b| *b != join);
            if not || mixed || (join == "or" && !any) {
                let other = if not { "not" } else { "and" };
                let m = format!("`{join}` cannot stand next to `{other}` without parentheses");
                let help = "write parentheses around the parts that belong together";
                return self.helped(&t[i..=i], m, help);
            }
            i = self.part(t, i + 1, depth)?;
            between = Some(join);
        }
        Ok(())
    }

    /// Something in parentheses, or a function. Returns what is after it.
    fn part(&self, t: &[Token], i: usize, depth: usize) -> Result<usize, Problem> {
        let rest = t.get(i..).unwrap_or_default();
        match rest.first().map(|t| &t.kind) {
            Some(Kind::Open('(')) => {
                let end = close(rest);
                let inner = &rest[1..end];
                let nested = match inner.first().map(|t| &t.kind) {
                    // Not `calc(1px) < width` and the like.
                    Some(Kind::Open('(') | Kind::Function(_)) => !matches!(
                        inner.get(close(inner) + 1).map(|t| &t.kind),
                        Some(Kind::Delim('<' | '>' | '=' | '/'))
                    ),
                    Some(Kind::Ident(w)) => {
                        w.eq_ignore_ascii_case("not")
                            && !matches!(inner.get(1).map(|t| &t.kind), Some(Kind::Colon))
                    }
                    _ => false,
                };
                if nested {
                    self.condition(inner, true, depth + 1).map_err(part_only)?;
                } else if self.at == "supports" {
                    self.declaration(inner, &rest[..=end])?;
                } else {
                    self.feature(inner, &rest[..=end]).map_err(part_only)?;
                }
                Ok(i + end + 1)
            }
            // `selector(…)`, `style(…)`, or something newer.
            Some(Kind::Function(f))
                if !matches!(f.to_ascii_lowercase().as_str(), "and" | "or" | "not") =>
            {
                Ok(i + close(rest) + 1)
            }
            Some(Kind::Function(_)) => self.joined(&rest[..1], "").map(|()| i),
            Some(_) => {
                let end = rest
                    .iter()
                    .position(|t| word(Some(t)).is_some_and(|w| w == "and" || w == "or"));
                let bare = &rest[..end.unwrap_or(rest.len()).max(1)];
                let text = self.text(bare);
                let m = format!("`{text}` has no parentheses around it");
                self.write(bare, m, format!("({text})")).map(|()| i)
            }
            None => {
                let from = i.saturating_sub(1).min(t.len().saturating_sub(1));
                let m = format!("a condition is missing after `{}`", self.text(&t[from..]));
                Err(self.problem(&t[from..], true, m))
            }
        }
    }

    /// `(display: grid)`
    fn declaration(&self, t: &[Token], whole: &[Token]) -> Found {
        let odd = |t: &Token| !matches!(t.kind, Kind::Ident(_));
        if t.is_empty() || t.iter().any(odd) {
            return Ok(());
        }
        let m = format!("`{}` asks for a property without a value", self.text(whole));
        let help = format!("write a value, as in `({}: initial)`", self.text(t));
        Err(Problem {
            help: Some(help),
            note: Some("this part is never true"),
            ..self.problem(whole, false, m)
        })
    }

    /// `(min-width: 1px)`, `(1px < width <= 2px)` or `(hover)`.
    fn feature(&self, t: &[Token], whole: &[Token]) -> Found {
        let shown = self.text(whole);
        let compares = |t: &Token| matches!(t.kind, Kind::Delim('<' | '>' | '='));
        if t.iter().any(compares) {
            return self.range(t, whole);
        }
        let Some(name) = word(t.first()) else {
            return Err(self.problem(whole, false, format!("`{shown}` is not a condition")));
        };
        let takes = match self.known(&name, &t[..1]) {
            Ok(Some(k)) => k,
            other => return other.map(|_| ()),
        };
        match t.get(1).map(|t| &t.kind) {
            None if takes.0 & ALONE != 0 => Ok(()),
            None => {
                let m = format!("`{name}` needs a value");
                self.helped(whole, m, format!("write `({name}: ...)`"))
            }
            Some(Kind::Colon) if t.len() == 2 => {
                let m = format!("`{name}` has no value");
                Err(self.problem(whole, true, m))
            }
            Some(Kind::Colon) => self.value(&name, takes, &t[2..]),
            Some(_) => {
                let m = format!("a colon is missing in `{shown}`");
                self.write(whole, m, format!("({name}: {})", self.text(&t[1..])))
            }
        }
    }

    fn range(&self, t: &[Token], whole: &[Token]) -> Found {
        let mut sides: Vec<&[Token]> = Vec::new();
        let mut ops: Vec<char> = Vec::new();
        let mut from = 0;
        let mut i = 0;
        while i < t.len() {
            match t[i].kind {
                Kind::Open(_) | Kind::Function(_) => i += close(&t[i..]),
                Kind::Delim(c @ ('<' | '>' | '=')) => {
                    sides.push(&t[from..i]);
                    ops.push(c);
                    // `<=` is one, without a space in it.
                    let next = t.get(i + 1);
                    let joined = next.is_some_and(|n| {
                        c != '=' && n.kind == Kind::Delim('=') && n.span.start == t[i].span.end
                    });
                    i += usize::from(joined);
                    from = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        sides.push(t.get(from..).unwrap_or_default());
        let shown = self.text(whole);
        let broken = |why: &str| Err(self.problem(whole, true, format!("`{shown}` {why}")));
        let name_of = |s: &[Token]| (s.len() == 1).then(|| word(s.first())).flatten();
        if sides.iter().any(|s| s.is_empty()) {
            return broken("compares with nothing");
        }
        // `(p3 = color-gamut)`, which Firefox takes.
        if sides.len() == 2 && sides.iter().all(|s| name_of(s).is_some()) {
            return Ok(());
        }
        let at = match sides.len() {
            2 => usize::from(name_of(sides[0]).is_none()),
            3 if ops[0] == ops[1] && ops[0] != '=' => 1,
            3 => return broken("compares in two directions"),
            _ => return broken("has too many comparisons"),
        };
        let Some(name) = name_of(sides[at]) else {
            return broken("names no feature");
        };
        let takes = match self.known(&name, sides[at]) {
            Ok(Some(k)) => k,
            other => return other.map(|_| ()),
        };
        if takes.0 & RANGE == 0 {
            let plain = name
                .strip_prefix("min-")
                .or_else(|| name.strip_prefix("max-"));
            // Firefox takes `(0 <= grid)` and `(0 <= grid < 1)`, although not
            // `(grid >= 0)`.
            if at == 1 && plain.is_none() {
                return Ok(());
            }
            let m = format!("`{name}` cannot be compared");
            let help = match plain {
                Some(p) => format!("write `{p}` here, or `({name}: ...)`"),
                None => format!("write `({name}: ...)`"),
            };
            return self.helped(whole, m, help);
        }
        for (k, side) in sides.iter().enumerate() {
            if k != at {
                self.value(&name, takes, side)?;
            }
        }
        Ok(())
    }

    /// `None` for what is left alone.
    fn known(&self, name: &str, t: &[Token]) -> Result<Option<(u16, &'static str)>, Problem> {
        // Custom media, and features for one browser.
        if name.starts_with('-') && !name.starts_with("-webkit-") {
            return Ok(None);
        }
        let table = if self.at == "media" { MEDIA } else { CONTAINER };
        if let Ok(i) = table.binary_search_by_key(&name, |f| f.0) {
            return Ok(Some((table[i].1, table[i].2)));
        }
        if name.starts_with('-') {
            return Ok(None);
        }
        let planned = self.at == "media" && SPECIFIED_FEATURES.contains(&name);
        let m = format!("no tested browser knows the feature `{name}`");
        Err(Problem {
            typo: (!planned).then(|| {
                let names = table.iter().map(|f| f.0).filter(|n| !n.starts_with('-'));
                (name.to_string(), names.collect())
            }),
            planned,
            ..self.problem(t, false, m)
        })
    }

    fn value(&self, name: &str, (takes, words): (u16, &'static str), t: &[Token]) -> Found {
        let text = self.text(t);
        let refused = || format!("no tested browser accepts `{text}` for `{name}`");
        let var = |t: &Token| matches!(&t.kind, Kind::Function(f) if f.eq_ignore_ascii_case("var"));
        if self.at == "media" && t.iter().any(var) {
            let m = format!("`{text}` cannot be in a media query");
            let help = "custom properties belong to elements, and a media query to none; write \
                 the value itself";
            return self.helped(t, m, help);
        }
        if t.iter().any(|t| matches!(t.kind, Kind::Function(_))) {
            let space = |t: &&Token| !matches!(t.kind, Kind::Whitespace | Kind::Comment);
            let solid: Vec<&Token> = t.iter().filter(space).collect();
            if let Some(p) = judge_functions(&solid, self.src, &mut Vec::new()) {
                // Its places are those in this prelude.
                let shift = |s: Span| Span::new(self.first + s.start, self.first + s.end);
                return Err(Problem {
                    code: CODE,
                    span: p.span.map(shift),
                    edit: p.edit.map(|(s, text)| (shift(s), text)),
                    note: Some(WHOLE),
                    ..p
                });
            }
            return Ok(());
        }
        let kind = match t {
            [a, slash, b] if slash.kind == Kind::Delim('/') => {
                let number = |t: &Token| matches!(t.kind, Kind::Number(_));
                if number(a) && number(b) { RATIO } else { 0 }
            }
            [one] => match &one.kind {
                Kind::Ident(w) => {
                    let w = w.to_ascii_lowercase();
                    if words.split(' ').any(|k| k == w) {
                        return Ok(());
                    }
                    return Err(Problem {
                        typo: Some((w, words.split_ascii_whitespace().collect())),
                        help: (!words.is_empty())
                            .then(|| format!("use one of: {}", words.replace(' ', ", "))),
                        ..self.problem(t, false, refused())
                    });
                }
                Kind::Number(n) if *n == 0.0 => ZERO | NUMBER,
                Kind::Number(_) => {
                    if takes & NUMBER == 0 && takes & LENGTH != 0 {
                        let text = format!("{text}px");
                        let help = format!("a length needs a unit: `{text}`");
                        return self.write(t, refused(), text).map_err(|p| Problem {
                            help: Some(help),
                            ..p
                        });
                    }
                    NUMBER
                }
                Kind::Dimension(_, u) => match u.to_ascii_lowercase().as_str() {
                    "dpi" | "dpcm" | "dppx" | "x" => RESOLUTION,
                    "s" | "ms" | "deg" | "rad" | "grad" | "turn" | "fr" | "hz" | "khz" | "db"
                    | "st" => 0,
                    u if UNITS.contains(&u) => LENGTH,
                    _ => 0,
                },
                _ => 0,
            },
            _ => 0,
        };
        if takes & kind != 0 {
            return Ok(());
        }
        Err(self.problem(t, false, refused()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_browsers_understand_is_left_alone() {
        for (at, ok) in [
            ("media", ""),
            ("media", "screen"),
            ("media", "only screen and (min-width: 100px), print"),
            ("media", "not all and (monochrome)"),
            ("media", "(min-width: 0) and (max-width: 63.9375em)"),
            ("media", "(20rem <= width < 40rem)"),
            ("media", "((width > 1px) or (hover)) and (not (color))"),
            ("media", "(high <= dynamic-range < standard)"),
            (
                "media",
                "(-webkit-min-device-pixel-ratio: 1.5), (min-resolution: 144dpi)",
            ),
            ("media", "(aspect-ratio > 16 / 9)"),
            ("media", "(min-width: calc(1px + 1em))"),
            ("media", "(-ms-high-contrast: none), (--custom)"),
            ("media", "(min-width: $bp) and (max-width: #{$x})"),
            ("media", "screen(md)"),
            ("container", "card (min-width: 400px)"),
            ("container", "(width > 1px) and style(--a: b)"),
            ("container", "card"),
            (
                "supports",
                "(display: grid) and (not (display: inline-grid))",
            ),
            ("supports", "selector(:has(a))"),
        ] {
            let found = check(at, ok, 0);
            assert!(found.is_empty(), "{at} {ok}: {}", found[0].message);
        }
    }

    #[test]
    fn what_they_do_not_understand() {
        for (at, bad, want) in [
            ("media", "(min-widht: 1px)", "min-widht"),
            ("media", "(min-width: 100)", "100"),
            ("media", "(100px < min-width)", "(100px < min-width)"),
            ("media", "(min-width: var(--bp))", "var(--bp)"),
            (
                "media",
                "print, screen and (max-width 100px)",
                "(max-width 100px)",
            ),
            ("media", "screen and(min-width: 1px)", "and("),
            ("media", "screen and max-width: 100px", "max-width: 100px"),
            ("media", "max-width: 100px", "max-width: 100px"),
            ("media", "screan and (hover)", "screan"),
            ("media", "(hover) and (color) or (grid)", "or"),
            ("media", "(prefers-color-scheme: drak)", "drak"),
            ("media", "(min-width > 1px)", "(min-width > 1px)"),
            ("media", "(1px < width > 2px)", "(1px < width > 2px)"),
            ("media", "print and", "and"),
            ("container", "card (min-width: 400)", "400"),
            ("container", "(resolution: 2x)", "resolution"),
            ("supports", "display: grid", "display: grid"),
            ("supports", "(display)", "(display)"),
        ] {
            let found = check(at, bad, 7);
            assert_eq!(found.len(), 1, "{at} {bad}");
            let span = found[0].span.unwrap();
            assert_eq!(&bad[span.start - 7..span.end - 7], want, "{at} {bad}");
        }
        assert_eq!(check("media", "(a) and (b), (c)", 0).len(), 2);
    }
}
