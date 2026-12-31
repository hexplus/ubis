//! What only some of the tested browsers have. By itself that is no mistake,
//! so it is reported only for the browsers that a project names. It also keeps
//! others from calling a declaration the winner that a browser skips.

use crate::diagnostic::{Diagnostic, Severity};
use crate::validity::{GROUPS, SUBSTITUTES};
use crate::validity_data::{
    BROWSERS, EVERY_FUNCTION, EVERY_UNIT, LACKS, PROPERTIES, SOME_CLASSES, SOME_ELEMENTS,
    SOME_FEATURES, SOME_FUNCTIONS, SOME_PROPERTIES, SOME_RULES, SOME_UNITS, WORDS,
};
use std::collections::HashMap;
use ubis_cascade::property::write_set;
use ubis_syntax::{Declaration, Item, Kind, Sheet, Span, Token, lex};

/// Browsers, as bits in the order of [`BROWSERS`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Browsers(u8);

impl Browsers {
    pub const NAMES: [&str; 3] = ["chromium", "firefox", "webkit"];

    pub fn add(&mut self, name: &str) -> Result<(), String> {
        let Some(i) = Self::NAMES.iter().position(|n| *n == name) else {
            return Err(format!(
                "no browser is called `{name}` here; there are `chromium` (also Chrome and Edge), \
                 `firefox` and `webkit` (also Safari)"
            ));
        };
        self.0 |= 1 << i;
        Ok(())
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Bits of the browsers that lack something. The upper ones are those that lack
/// it for certain: the WebKit that was asked is not all of Safari.
const CERTAIN: u32 = 3;

fn mask(list: &[(&str, u8)], name: &str) -> u8 {
    list.binary_search_by_key(&name, |x| x.0)
        .map_or(0, |i| list[i].1)
}

fn prefixed(word: &str) -> bool {
    word.starts_with('-') && !word.starts_with("--")
}

/// The parts of a declaration that some browsers do not take, and which. With
/// `var()` and the like the others are only looked at if `strict`, because
/// browsers take the declaration first.
fn offences(d: &str, name_span: Span, tokens: &[Token], strict: bool) -> Vec<(u8, Span)> {
    let mut out = Vec::new();
    if d.starts_with("--") {
        return out;
    }
    let whole = mask(SOME_PROPERTIES, d);
    if whole != 0 {
        out.push((whole, name_span));
    }
    let later = !strict
        && tokens.iter().any(|t| {
            matches!(&t.kind, Kind::Function(f) if SUBSTITUTES.contains(&&*f.to_ascii_lowercase()))
        });
    let which = |name: &str, fits: &dyn Fn(u32, &str) -> bool| {
        let mut out = 0;
        for (i, list) in LACKS.iter().enumerate().filter(|_| !later) {
            let Ok(at) = list.binary_search_by_key(&name, |l| l.0) else {
                continue;
            };
            let (_, kinds, words, certain) = list[at];
            if fits(kinds, words) {
                out |= 1 << i;
            }
            // Of the kinds in WebKit nobody else says anything.
            let kinds = if i == 2 { 0 } else { kinds };
            if fits(kinds, certain.unwrap_or(words)) {
                out |= 1 << i << CERTAIN;
            }
        }
        out
    };
    let has = |words: &str, w: &str| words.split(' ').any(|k| k == w);
    let own = PROPERTIES.binary_search_by_key(&d, |p| p.0);
    let own = own.map_or("", |i| WORDS[PROPERTIES[i].3 as usize]);
    let parts = write_set(d).unwrap_or_default();
    let blank = |t: &&Token| !matches!(t.kind, Kind::Whitespace | Kind::Comment);
    let alone = tokens.iter().filter(blank).count() == 1;
    let kind = |bit: u32| {
        if alone {
            which(d, &|kinds, _| kinds & bit != 0)
        } else {
            0
        }
    };
    let mut depth = 0;
    for t in tokens {
        let m = match &t.kind {
            Kind::Ident(w) if depth == 0 => {
                let w = w.to_ascii_lowercase();
                let here = |name: &str| which(name, &|_, words| has(words, &w));
                // What a part does not take, the whole hardly does.
                if has(own, &w) {
                    here(d)
                } else {
                    parts.iter().fold(here(d), |m, p| m | here(p))
                }
            }
            Kind::Function(f) => {
                depth += 1;
                let f = f.to_ascii_lowercase();
                let group = GROUPS
                    .iter()
                    .find(|g| g.1.contains(&&*f))
                    .map_or(0, |g| g.0);
                let own = if depth == 1 {
                    which(d, &|kinds, _| kinds & group != 0)
                } else {
                    0
                };
                mask(SOME_FUNCTIONS, &f) | own
            }
            Kind::Open(_) => {
                depth += 1;
                0
            }
            Kind::Close(_) => {
                depth -= 1;
                0
            }
            Kind::Dimension(_, u) => mask(SOME_UNITS, &u.to_ascii_lowercase()),
            // The order of the kinds is that of the constants in `validity`.
            Kind::Number(n) => kind(if *n == 0.0 { 1 << 9 } else { 1 }),
            Kind::Percentage => kind(1 << 2),
            Kind::String(_) => kind(1 << 7),
            _ => 0,
        };
        if m != 0 {
            out.push((m, t.span));
        }
    }
    out
}

/// Does nothing speak against every tested browser taking this declaration, if
/// one of them does?
pub fn everywhere(name: &str, value: &str) -> bool {
    let known = PROPERTIES.binary_search_by_key(&name, |p| p.0).is_ok();
    name.starts_with("--")
        || known && mask(SOME_PROPERTIES, name) == 0 && everywhere_value(name, value)
}

/// The same for the value alone.
pub fn everywhere_value(name: &str, value: &str) -> bool {
    if name.starts_with("--") {
        return true;
    }
    let has = |list: &[&str], x: &str| list.binary_search(&x).is_ok();
    let tokens = lex(value).tokens;
    let nowhere = Span::new(usize::MAX, usize::MAX);
    offences(name, nowhere, &tokens, true)
        .iter()
        .all(|(_, at)| *at == nowhere)
        && tokens.iter().all(|t| match &t.kind {
            Kind::Ident(w) => !prefixed(w),
            Kind::Function(f) => {
                f.starts_with("--") || has(EVERY_FUNCTION, &f.to_ascii_lowercase())
            }
            Kind::Dimension(_, u) => has(EVERY_UNIT, &u.to_ascii_lowercase()),
            _ => true,
        })
}

struct Checker<'a> {
    source: usize,
    src: &'a str,
    sheet: &'a Sheet,
    wanted: u8,
    out: Vec<Diagnostic>,
    seen: HashMap<String, usize>,
}

/// Reports what one of these browsers does not have. Whatever is in an
/// `@supports` that asks for it is fine, and so is a declaration next to
/// another one of the same property that the browser takes.
pub fn check(source: usize, src: &str, sheet: &Sheet, wanted: Browsers, out: &mut Vec<Diagnostic>) {
    if wanted.is_empty() {
        return;
    }
    let mut c = Checker {
        source,
        src,
        sheet,
        wanted: wanted.0,
        out: Vec::new(),
        seen: HashMap::new(),
    };
    c.items(&sheet.items, false, &mut Vec::new());
    out.append(&mut c.out);
}

/// `Firefox 162 and WebKit 27.2`, and whether they are several.
fn names(mask: u8) -> (String, bool) {
    let list: Vec<&str> = (0..3)
        .filter(|i| mask & 1 << i != 0)
        .map(|i| BROWSERS[i])
        .collect();
    (list.join(" and "), list.len() > 1)
}

impl<'a> Checker<'a> {
    /// `asked` are the conditions of the `@supports` around, in lower case.
    fn items(&mut self, items: &'a [Item], styled: bool, asked: &mut Vec<String>) {
        if styled {
            self.declarations(items, asked);
        }
        for item in items {
            match item {
                Item::Style(r) => {
                    self.selector(&self.sheet.tokens[r.prelude_tokens.clone()], asked);
                    self.items(&r.items, true, asked);
                }
                Item::At(r) => {
                    let name = r.name.as_str();
                    let m = mask(SOME_RULES, name);
                    self.report(m, r.name_span, &format!("@{name}"), "know", asked, name);
                    match name {
                        "supports" => {
                            asked.push(r.prelude.of(self.src).to_ascii_lowercase());
                            self.items(&r.items, styled, asked);
                            asked.pop();
                        }
                        "media" => {
                            self.features(&self.sheet.tokens[r.prelude_tokens.clone()], asked);
                            self.items(&r.items, styled, asked);
                        }
                        "container" | "layer" | "scope" | "starting-style" => {
                            self.items(&r.items, styled || name == "scope", asked);
                        }
                        "keyframes" => {
                            for item in &r.items {
                                if let Item::Style(frame) = item {
                                    self.items(&frame.items, true, asked);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn declarations(&mut self, items: &'a [Item], asked: &[String]) {
        let all: Vec<&Declaration> = items
            .iter()
            .filter_map(|i| match i {
                Item::Declaration(d) => Some(d),
                _ => None,
            })
            .collect();
        let mut missing = Vec::new();
        for d in &all {
            let tokens = &self.sheet.tokens[d.value_tokens.clone()];
            missing.push(offences(&d.name, d.name_span, tokens, false));
        }
        // Who writes `-webkit-fill-available` too has thought about it.
        let other = |d: &Declaration| {
            let tokens = &self.sheet.tokens[d.value_tokens.clone()];
            let own = |t: &Token| match &t.kind {
                Kind::Ident(w) | Kind::Function(w) => prefixed(w),
                _ => false,
            };
            tokens.iter().any(own)
        };
        for (d, offences) in all.iter().zip(&missing) {
            if offences.is_empty() || prefixed(&d.name) || other(d) {
                continue;
            }
            let own = write_set(&d.name);
            let covers = |e: &Declaration| {
                let plain = ["-webkit-", "-moz-", "-ms-"]
                    .iter()
                    .find_map(|p| e.name.strip_prefix(p));
                e.name == d.name
                    || plain == Some(&d.name)
                    || match (&own, write_set(&e.name)) {
                        (Some(own), Some(all)) => own.iter().all(|p| all.contains(p)),
                        _ => false,
                    }
            };
            let mut open = self.wanted << CERTAIN;
            for (e, theirs) in all.iter().zip(&missing) {
                if !std::ptr::eq(*d, *e) && covers(e) {
                    open &= if other(e) {
                        0
                    } else {
                        theirs.iter().fold(0, |m, o| m | o.0)
                    };
                }
            }
            for &(m, span) in offences {
                let text = span.of(self.src).trim_end_matches('(');
                if span == d.name_span {
                    self.report(m & open, span, text, "know", asked, &d.name);
                } else {
                    let shown = format!("{}: {text}", d.name);
                    self.report(m & open, span, &shown, "accept", asked, &d.name);
                }
            }
        }
    }

    fn selector(&mut self, tokens: &'a [Token], asked: &[String]) {
        // `:is()` and `:where()` leave out what they do not know.
        let mut forgiving = Vec::new();
        for (i, t) in tokens.iter().enumerate() {
            let colon = |n: usize| i >= n && tokens[i - n].kind == Kind::Colon;
            if let Kind::Ident(w) | Kind::Function(w) = &t.kind
                && colon(1)
                && !forgiving.contains(&true)
            {
                let w = w.to_ascii_lowercase();
                let two = colon(2);
                let m = mask(if two { SOME_ELEMENTS } else { SOME_CLASSES }, &w);
                let shown = format!("{}{w}", if two { "::" } else { ":" });
                self.report(m, t.span, &shown, "know", asked, &w);
            }
            match &t.kind {
                Kind::Function(f) => forgiving.push(matches!(f.as_str(), "is" | "where")),
                Kind::Open(_) => forgiving.push(false),
                Kind::Close(_) => {
                    forgiving.pop();
                }
                _ => {}
            }
        }
    }

    fn features(&mut self, tokens: &'a [Token], asked: &[String]) {
        // In a list the other queries still count.
        if tokens.iter().any(|t| t.kind == Kind::Comma) {
            return;
        }
        for t in tokens {
            let Kind::Ident(w) = &t.kind else { continue };
            let w = w.to_ascii_lowercase();
            if !w.contains("-moz-") && !w.contains("-webkit-") {
                let m = mask(SOME_FEATURES, &w);
                self.report(m, t.span, &format!("({w})"), "know", asked, &w);
            }
        }
    }

    fn report(
        &mut self,
        mask: u8,
        span: Span,
        what: &str,
        verb: &str,
        asked: &[String],
        name: &str,
    ) {
        let mask = mask >> CERTAIN & self.wanted;
        if mask == 0 || asked.iter().any(|a| a.contains(name)) {
            return;
        }
        let source = self.source;
        if let Some(&i) = self.seen.get(what) {
            self.out[i].also(source, span, "here too");
            return;
        }
        let (who, several) = names(mask);
        let does = if several { "do" } else { "does" };
        let message = format!("{who} {does} not {verb} `{what}`");
        let help = match what.starts_with([':', '@', '(']) {
            false => {
                "write another value before it for the others, or put it in an `@supports` that asks for it"
            }
            true if what.starts_with(':') => {
                "give it a rule of its own: a browser that does not know it drops the whole rule"
            }
            true => "see what the page does without it",
        };
        self.seen.insert(what.to_string(), self.out.len());
        self.out.push(
            Diagnostic::new("UB0015", Severity::Warning, message, source, span)
                .possible()
                .note("other versions may differ")
                .help(help),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_syntax::parse;

    #[test]
    fn what_every_browser_takes() {
        for (name, value, want) in [
            ("width", "10px", true),
            ("width", "stretch", false),
            ("width", "-moz-available", false),
            ("width", "calc(1px + 2cqw)", true),
            ("width", "calc-size(auto, size)", false),
            ("width", "fit-content(1px)", false),
            ("grid-template-columns", "fit-content(1px) 1fr", true),
            ("display", "inline flex", true),
            ("display", "inline grid-lanes", false),
            ("animation", "a 1s", true),
            ("-webkit-box-reflect", "below", false),
            ("--a", "whatever", true),
            ("nothing", "1px", false),
        ] {
            assert_eq!(everywhere(name, value), want, "{name}: {value}");
        }
    }

    #[test]
    fn data_is_sorted() {
        for list in [
            SOME_PROPERTIES,
            SOME_FUNCTIONS,
            SOME_UNITS,
            SOME_CLASSES,
            SOME_ELEMENTS,
            SOME_RULES,
            SOME_FEATURES,
        ] {
            assert!(list.windows(2).all(|w| w[0].0 < w[1].0));
        }
        for list in LACKS {
            assert!(list.windows(2).all(|w| w[0].0 < w[1].0));
        }
        assert!(EVERY_FUNCTION.is_sorted() && EVERY_UNIT.is_sorted());
    }

    #[test]
    fn what_a_project_names() {
        let found = |css: &str, wanted: &[&str]| {
            let mut browsers = Browsers::default();
            wanted.iter().for_each(|w| browsers.add(w).unwrap());
            let mut out = Vec::new();
            check(0, css, &parse(css), browsers, &mut out);
            out.into_iter().map(|d| d.message).collect::<Vec<_>>()
        };
        let all = &Browsers::NAMES[..];
        let one = |css: &str| {
            let list = found(css, all);
            assert_eq!(list.len(), 1, "{css}: {list:?}");
            list[0].clone()
        };
        assert!(one("a{width:stretch}").contains("not accept `width: stretch`"));
        assert!(one("a{width:calc-size(auto,size)}").contains("Firefox"));
        assert!(one("a:heading{top:0}").contains("Chromium"));
        assert!(one("@function --a(){result:1}").contains("not know `@function`"));
        assert!(one("@media (prefers-reduced-transparency){}").contains(" and "));
        assert!(one("@keyframes a{to{width:stretch}}").contains("stretch"));
        assert_eq!(
            found("a{width:calc-size(auto,size)}", &["chromium"]),
            [""; 0]
        );
        assert_eq!(found("a{width:stretch}", &[]), [""; 0]);
        for fine in [
            "a{width:100%;width:stretch}",
            "a{width:-webkit-fill-available;width:stretch}",
            "a{width:-moz-available}",
            "a{vertical-align:bottom}",
            "a{display:grid-lanes var(--a)}",
            "@supports (width: stretch){a{width:stretch}}",
            "a:is(:heading){top:0}",
            "a{--a:stretch;color:red}",
            "@supports selector(:heading){a:heading{top:0}}",
            "@media print,(prefers-reduced-transparency){}",
            // The WebKit that was asked has none, but Safari does.
            "a{overscroll-behavior:contain;scrollbar-color:red blue}",
        ] {
            assert_eq!(found(fine, all), [""; 0], "{fine}");
        }
        assert!(Browsers::default().add("safari").is_err());
    }
}
