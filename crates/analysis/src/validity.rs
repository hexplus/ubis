//! Names and values that browsers discard. What each property takes was asked
//! of real ones (`tools/gen-validity.mjs`), so a finding means that none of
//! them accepts it, and what cannot be judged is left alone. A newer browser may
//! accept more, which is why most findings are only possible.

use crate::diagnostic::{Diagnostic, Edit, Fix, Severity, distance, suggest};
use crate::matching::unknown_pseudos;
use crate::validity_data::{
    AT_RULES, COLORS, EVERY_FUNCTION, EVERY_UNIT, FUNCTIONS, KNOWN, PROPERTIES, PSEUDO_CLASSES,
    PSEUDO_ELEMENTS, SOME, SOME_PROPERTIES, SPECIFIED, SPECIFIED_PSEUDOS, UNITS, WIDE, WORDS,
};
use crate::{at_rules, conditions, grammar};
use std::collections::{HashMap, HashSet};
use ubis_cascade::Tri;
use ubis_cascade::property::write_set;
use ubis_syntax::{
    Declaration, Item, Kind, Sheet, Span, Token, lex, normalize,
    selector::{parse_list, parse_scoped},
};

/// The kinds of a value, as bits in [`PROPERTIES`].
const NUMBER: u32 = 1;
const LENGTH: u32 = 1 << 1;
const PERCENTAGE: u32 = 1 << 2;
const TIME: u32 = 1 << 3;
const ANGLE: u32 = 1 << 4;
const FLEX: u32 = 1 << 5;
const COLOR: u32 = 1 << 6;
const STRING: u32 = 1 << 7;
const URL: u32 = 1 << 8;
const ZERO: u32 = 1 << 9;
/// Functions by what they give, in the order of `GROUPS` in the generator.
/// About others nothing is said.
const GROUPS: [(u32, &[&str]); 8] = [
    (
        COLOR,
        &[
            "rgb",
            "rgba",
            "hsl",
            "hsla",
            "hwb",
            "lab",
            "lch",
            "oklab",
            "oklch",
            "color",
            "color-mix",
        ],
    ),
    (
        1 << 11,
        &[
            "linear-gradient",
            "radial-gradient",
            "conic-gradient",
            "repeating-linear-gradient",
            "repeating-radial-gradient",
            "repeating-conic-gradient",
            "image-set",
        ],
    ),
    (
        1 << 12,
        &[
            "translate",
            "translatex",
            "translatey",
            "translatez",
            "translate3d",
            "rotate",
            "rotatex",
            "rotatey",
            "rotatez",
            "rotate3d",
            "scale",
            "scalex",
            "scaley",
            "scalez",
            "scale3d",
            "skew",
            "skewx",
            "skewy",
            "matrix",
            "matrix3d",
            "perspective",
        ],
    ),
    (
        1 << 13,
        &[
            "blur",
            "brightness",
            "contrast",
            "drop-shadow",
            "grayscale",
            "hue-rotate",
            "invert",
            "saturate",
            "sepia",
            "opacity",
        ],
    ),
    (1 << 14, &["cubic-bezier", "steps", "linear"]),
    (
        1 << 15,
        &["circle", "ellipse", "inset", "polygon", "path", "rect"],
    ),
    (1 << 16, &["minmax", "repeat", "fit-content"]),
    (1 << 17, &["counter", "counters"]),
];
/// Takes names that authors choose, so no word is wrong. The same bit in the
/// second column says that there can be several parts.
const NAMES: u32 = 1 << 18;
/// In the second column: a comma has to be between two parts.
const COMMAS: u32 = 1 << 19;
/// In the second column: a comma can be nowhere.
const NO_COMMA: u32 = 1 << 20;

/// Functions that put in something else, which is not known here.
const SUBSTITUTES: [&str; 5] = ["var", "env", "attr", "if", "inherit"];

/// Units that people write often, for a misspelled one.
const COMMON: [&str; 9] = ["px", "em", "rem", "vh", "vw", "ms", "deg", "fr", "ch"];

/// Longer names are not compared with others.
const MAX_NAME: usize = 40;

struct Checker<'a> {
    source: usize,
    src: &'a str,
    sheet: &'a Sheet,
    /// One kind of mistake is reported once, with a few of its places.
    found: Vec<Diagnostic>,
    seen: HashMap<String, usize>,
    /// In a recipe, where the compiler reports selectors it cannot read.
    recipe: bool,
    keyframe: bool,
    /// Directly in `@scope`, or in a group there.
    scoped: bool,
    /// What `@value` of CSS Modules defines. It can stand for anything.
    values: HashSet<&'a str>,
}

/// Properties, values and selectors in style rules, and names of at-rules.
/// `ours` are at-rules that the compiler reads.
pub fn check(source: usize, src: &str, sheet: &Sheet, ours: &[&str], out: &mut Vec<Diagnostic>) {
    let mut c = Checker {
        source,
        src,
        sheet,
        found: Vec::new(),
        seen: HashMap::new(),
        recipe: false,
        keyframe: false,
        scoped: false,
        values: values(sheet),
    };
    c.items(&sheet.items, Place::Rules, ours, &mut Vec::new());
    out.extend(c.found);
}

/// `@value a: 1px, b: 2px;` and `@value a, b as c from "./d.css";`
fn values(sheet: &Sheet) -> HashSet<&str> {
    let mut out = HashSet::new();
    for item in &sheet.items {
        let Item::At(r) = item else { continue };
        if r.name != "value" {
            continue;
        }
        for t in &sheet.tokens[r.prelude_tokens.clone()] {
            match &t.kind {
                Kind::Ident(w) => {
                    out.insert(w.as_str());
                }
                Kind::Colon => break,
                _ => {}
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// Style rules can come here, and declarations cannot.
    Rules,
    /// In a rule with the properties of elements.
    Style,
    Keyframes,
    /// Something with declarations of its own, as in `@font-face`.
    Other,
}

/// What a selector is relative to.
#[derive(Clone, Copy)]
enum Around {
    Nothing,
    Rule,
    Scope,
}

impl<'a> Checker<'a> {
    /// `tested` are the conditions of the `@supports` around: whoever asks
    /// knows that not every browser takes it.
    fn items(&mut self, items: &'a [Item], place: Place, ours: &[&str], tested: &mut Vec<&'a str>) {
        for item in items {
            match item {
                Item::Declaration(d) if place == Place::Style || self.scoped => {
                    if self.keyframe && d.important {
                        let p = at_rules::important(d, self.src);
                        self.problems(vec![p]);
                    }
                    let asked = |t: &&str| t.to_ascii_lowercase().contains(&d.name);
                    if !d.name.starts_with("--") && !tested.iter().any(asked) {
                        self.declaration(d);
                    }
                }
                // Names that a CSS Module gives and takes.
                Item::Style(r)
                    if place == Place::Rules && {
                        let text = r.prelude.of(self.src).trim();
                        text == ":export" || text.starts_with(":import(")
                    } => {}
                Item::Style(r) => {
                    // One with a `;` in it is reported as broken syntax.
                    let broken = self.sheet.tokens[r.prelude_tokens.clone()]
                        .iter()
                        .any(|t| t.kind == Kind::Semicolon);
                    if matches!(place, Place::Rules | Place::Style) && !broken {
                        let around = match place {
                            _ if self.scoped => Around::Scope,
                            Place::Style => Around::Rule,
                            _ => Around::Nothing,
                        };
                        self.selector(r.prelude, around);
                    }
                    let scoped = std::mem::take(&mut self.scoped);
                    let outer = self.keyframe;
                    if place == Place::Keyframes && !broken {
                        self.keyframe = true;
                        let p = at_rules::keyframe(r.prelude, self.src);
                        self.problems(p.into_iter().collect());
                    }
                    let inner = match place {
                        Place::Other => Place::Other,
                        _ => Place::Style,
                    };
                    self.items(&r.items, inner, ours, tested);
                    self.keyframe = outer;
                    self.scoped = scoped;
                }
                Item::At(r) => {
                    let name = r.name.as_str();
                    if matches!(place, Place::Rules | Place::Style) {
                        let text = r.prelude.of(self.src);
                        if !self.replaced(&self.sheet.tokens[r.prelude_tokens.clone()]) {
                            self.problems(conditions::check(name, text, r.prelude.start));
                        }
                        // A recipe has rules of its own for this.
                        let styled = place == Place::Style && !self.recipe;
                        self.problems(at_rules::check(r, styled, self.src));
                    }
                    let inner = match name {
                        "supports" => {
                            tested.push(r.prelude.of(self.src));
                            self.items(&r.items, place, ours, tested);
                            tested.pop();
                            continue;
                        }
                        "media" | "container" | "layer" | "scope" | "starting-style" => place,
                        "keyframes" | "-webkit-keyframes" | "-moz-keyframes" => Place::Keyframes,
                        "recipe" | "variant" | "slot" if ours.contains(&name) => Place::Style,
                        _ => Place::Other,
                    };
                    if place != Place::Other
                        && !name.starts_with('-')
                        && !AT_RULES.contains(&name)
                        && !ours.contains(&name)
                    {
                        self.at_rule(name, r.name_span);
                    }
                    let outer = (self.recipe, self.scoped);
                    self.recipe |= name == "recipe" && inner == Place::Style;
                    self.scoped |= name == "scope";
                    self.items(&r.items, inner, ours, tested);
                    (self.recipe, self.scoped) = outer;
                }
                _ => {}
            }
        }
    }

    /// Does a tool put something else here, such as Tailwind for `theme(…)`?
    fn replaced(&self, tokens: &[Token]) -> bool {
        tokens.iter().any(|t| match &t.kind {
            Kind::Ident(w) => self.values.contains(w.as_str()),
            Kind::Function(f) => matches!(f.as_str(), "theme" | "--theme" | "screen"),
            _ => false,
        })
    }

    /// Report it, or count it if the same was said before.
    fn report(&mut self, key: String, span: Span, make: impl FnOnce() -> Diagnostic) {
        self.report_with(key, span, None, make);
    }

    fn report_with(
        &mut self,
        key: String,
        span: Span,
        edit: Option<(Span, String)>,
        make: impl FnOnce() -> Diagnostic,
    ) {
        let source = self.source;
        let edit = edit.map(|(span, text)| Edit { source, span, text });
        if let Some(&i) = self.seen.get(&key) {
            let d = &mut self.found[i];
            d.also(source, span, "here too");
            if let (Some(f), Some(e)) = (&mut d.fix, edit) {
                f.edits.push(e);
            }
            return;
        }
        self.seen.insert(key, self.found.len());
        let mut d = make();
        d.fix = edit.map(|e| Fix {
            safe: false,
            edits: vec![e],
        });
        self.found.push(d);
    }

    fn at_rule(&mut self, name: &str, span: Span) {
        let source = self.source;
        self.report(format!("@{name}"), span, || {
            let m = format!("no browser knows `@{name}`, and what is in it is skipped");
            let d = Diagnostic::new("UB0008", Severity::Warning, m, source, span).possible();
            near(d, name, AT_RULES.iter().copied())
        });
    }

    fn selector(&mut self, prelude: Span, around: Around) {
        let text = prelude.of(self.src);
        let source = self.source;
        let list = match around {
            Around::Nothing => parse_list(text, None),
            // Any parent will do: only the names are looked at.
            Around::Rule => {
                let parent = parse_list(".x", None).unwrap_or_default();
                parse_list(text, Some(&parent))
            }
            Around::Scope => parse_scoped(text),
        };
        let list = match list {
            Ok(l) => l,
            Err(e) if e.invalid && !self.recipe => {
                let m = format!(
                    "browsers drop this rule, because of its selector: {}",
                    e.message
                );
                self.report(format!("{{{text}"), prelude, || {
                    Diagnostic::new("UB0007", Severity::Warning, m, source, prelude)
                });
                return;
            }
            Err(_) => return,
        };
        // Parts such as `::-webkit-scrollbar` have states of their own.
        if text.contains("::-") {
            return;
        }
        let mut names = Vec::new();
        list.iter().for_each(|s| unknown_pseudos(s, &mut names));
        for name in names {
            let bare = name.trim_start_matches(':');
            let (word, _) = bare.split_once('(').unwrap_or((bare, ""));
            if word.starts_with('-') || word.is_empty() {
                continue;
            }
            // `:before` is also written with one colon.
            let two = name.starts_with("::");
            let known = if two { PSEUDO_ELEMENTS } else { PSEUDO_CLASSES };
            if known.contains(&word) {
                continue;
            }
            let at = find(text, &name).map_or(prelude, |i| {
                let start = prelude.start + i;
                Span::new(start, start + name.len() - bare.len() + word.len())
            });
            let planned = SPECIFIED_PSEUDOS.contains(&word);
            self.report(format!("{{{name}"), at, || {
                let shown = &name[..name.len() - bare.len() + word.len()];
                let d = Diagnostic::new(
                    "UB0007",
                    if planned {
                        Severity::Info
                    } else {
                        Severity::Warning
                    },
                    format!("no tested browser knows `{shown}`"),
                    source,
                    at,
                )
                .possible()
                .note("browsers drop the whole rule, also for the other selectors in its list");
                if planned {
                    return d.note("it is in a specification, so a newer browser may have it");
                }
                near(d, word, known.iter().copied())
            });
        }
    }

    fn declaration(&mut self, d: &Declaration) {
        // `-webkit-…` and the like are for one browser, and `_width` was for an old one.
        if d.name.starts_with(['-', '_']) {
            return;
        }
        let known = PROPERTIES.binary_search_by_key(&d.name.as_str(), |p| p.0);
        let source = self.source;
        let Ok(i) = known else {
            if d.name == "all" || write_set(&d.name).is_some() {
                return;
            }
            let name = &d.name;
            let planned = SPECIFIED.contains(&name.as_str());
            self.report(name.clone(), d.name_span, || {
                let severity = if planned {
                    Severity::Info
                } else {
                    Severity::Warning
                };
                let m = format!("no tested browser knows the property `{name}`");
                let x = Diagnostic::new("UB0004", severity, m, source, d.name_span).possible();
                if planned {
                    return x.note("it is in a specification, so a newer browser may have it");
                }
                let names = PROPERTIES.iter().map(|p| p.0);
                near(x, name, names.filter(|n| !n.starts_with('-')))
            });
            return;
        };
        let (_, takes, among, words) = PROPERTIES[i];
        let tokens = &self.sheet.tokens[d.value_tokens.clone()];
        if !self.values.is_empty() && self.replaced(tokens) {
            return;
        }
        let Some(mut problem) = judge(
            &d.name,
            (takes, among),
            WORDS[words as usize],
            tokens,
            self.src,
        ) else {
            return;
        };
        let value = normalize(d.value.of(self.src));
        let span = problem.span.unwrap_or(d.span);
        let edit = problem.edit.take();
        self.report_with(format!("{}:{value}", d.name), span, edit, || {
            problem
                .diagnostic(source, span)
                .note("browsers skip this declaration")
        });
    }

    fn problems(&mut self, problems: Vec<Problem>) {
        let source = self.source;
        for mut p in problems {
            let span = p.span.unwrap_or_default();
            let edit = p.edit.take();
            self.report_with(format!("{} {}", p.code, p.message), span, edit, || {
                p.diagnostic(source, span)
            });
        }
    }
}

/// A word of `animation` that is not the name of one.
pub(crate) fn animation_word(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    let longhands = [
        "animation-timing-function",
        "animation-direction",
        "animation-fill-mode",
        "animation-iteration-count",
        "animation-play-state",
        "animation-timeline",
        "animation-composition",
    ];
    WIDE.contains(&word.as_str())
        || word == "none"
        || longhands.iter().any(|p| {
            PROPERTIES.binary_search_by_key(p, |x| x.0).is_ok_and(|i| {
                WORDS[PROPERTIES[i].3 as usize]
                    .split(' ')
                    .any(|w| w == word)
            })
        })
}

/// Does a tested browser know this property?
pub(crate) fn is_property(name: &str) -> bool {
    PROPERTIES.binary_search_by_key(&name, |p| p.0).is_ok()
}

/// Do browsers take this declaration? `No` follows from the grammar of CSS,
/// `Unknown` means that no tested browser does.
pub fn accepted(name: &str, value: &str) -> Tri {
    if name.starts_with(['-', '_']) {
        return Tri::Yes;
    }
    let Ok(i) = PROPERTIES.binary_search_by_key(&name, |p| p.0) else {
        let known = name == "all" || write_set(name).is_some();
        return if known { Tri::Yes } else { Tri::Unknown };
    };
    let (_, takes, among, words) = PROPERTIES[i];
    match judge(
        name,
        (takes, among),
        WORDS[words as usize],
        &lex(value).tokens,
        value,
    ) {
        None => Tri::Yes,
        Some(p) if p.certain => Tri::No,
        Some(_) => Tri::Unknown,
    }
}

/// Does nothing speak against every tested browser taking this declaration, if
/// [`accepted`] says that one does? `name` is left out if only the value
/// matters.
pub fn everywhere(name: &str, value: &str) -> bool {
    if name.starts_with("--") {
        return true;
    }
    let every = |list: &[&str], x: &str| list.binary_search(&x).is_ok();
    let known = PROPERTIES.binary_search_by_key(&name, |p| p.0).is_ok();
    if !known || every(SOME_PROPERTIES, name) {
        return false;
    }
    everywhere_value(name, value)
}

/// The same for the value alone.
pub fn everywhere_value(name: &str, value: &str) -> bool {
    if name.starts_with("--") {
        return true;
    }
    let every = |list: &[&str], x: &str| list.binary_search(&x).is_ok();
    // What a part does not take, the whole does not either.
    let whole = write_set(name).unwrap_or_default();
    let of = |p: &&str| {
        let i = SOME.binary_search_by_key(p, |s| s.0).ok()?;
        Some((SOME[i].1, SOME[i].2))
    };
    let some: Vec<(u32, &str)> = whole.iter().chain([&name]).filter_map(of).collect();
    let tokens = lex(value).tokens;
    let alone = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment));
    let alone = alone.count() == 1;
    let own = SOME.binary_search_by_key(&name, |s| s.0);
    let kinds = own.map_or(0, |i| if alone { SOME[i].1 } else { 0 });
    tokens.iter().all(|t| match &t.kind {
        Kind::Ident(w) => {
            let w = w.to_ascii_lowercase();
            let prefixed = w.starts_with('-') && !w.starts_with("--");
            !prefixed && !some.iter().any(|(_, l)| l.split(' ').any(|k| k == w))
        }
        Kind::Function(f) => {
            let f = f.to_ascii_lowercase();
            f.starts_with("--") || every(EVERY_FUNCTION, &f)
        }
        Kind::Dimension(_, u) => every(EVERY_UNIT, &u.to_ascii_lowercase()),
        Kind::String(_) => kinds & STRING == 0,
        Kind::Number(_) => kinds & NUMBER == 0,
        Kind::Percentage => kinds & PERCENTAGE == 0,
        _ => true,
    })
}

/// Is this certainly a value that browsers take? For simple ones only; not a
/// word about any other.
pub(crate) fn surely(name: &str, value: &str) -> bool {
    /// These take one to four.
    const SIDES: [&str; 6] = [
        "margin",
        "padding",
        "inset",
        "scroll-margin",
        "scroll-padding",
        "border-width",
    ];
    let Ok(i) = PROPERTIES.binary_search_by_key(&name, |p| p.0) else {
        return false;
    };
    let (_, takes, _, words) = PROPERTIES[i];
    let has = |kind: u32| takes & kind != 0;
    let mut tokens = lex(value).tokens;
    tokens.retain(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment));
    let single = |t: &Token| match &t.kind {
        Kind::Ident(w) => {
            let w = &*w.to_ascii_lowercase();
            let own = WORDS[words as usize].split(' ').any(|k| k == w);
            own || (has(COLOR) && COLORS.binary_search(&w).is_ok())
        }
        // Some take only whole numbers.
        Kind::Number(n) => {
            has(NUMBER) && *n >= 1.0 && n.fract() == 0.0 && *n <= 100.0 || has(ZERO) && *n == 0.0
        }
        Kind::Percentage => has(PERCENTAGE) && !t.span.of(value).starts_with(['-', '+']),
        Kind::Dimension(n, u) => {
            let kind = match &*u.to_ascii_lowercase() {
                "px" | "em" | "rem" | "ch" | "ex" | "vw" | "vh" | "vmin" | "vmax" | "cm" | "mm"
                | "in" | "pt" | "pc" => LENGTH,
                "s" | "ms" => TIME,
                "deg" | "turn" | "rad" => ANGLE,
                _ => 0,
            };
            has(kind) && *n > 0.0
        }
        Kind::Hash(h, _) => {
            let hex = h.bytes().all(|b| b.is_ascii_hexdigit());
            has(COLOR) && hex && matches!(h.len(), 3 | 4 | 6 | 8)
        }
        _ => false,
    };
    match &tokens[..] {
        [
            Token {
                kind: Kind::Ident(w),
                ..
            },
        ] if WIDE.contains(&&*w.to_ascii_lowercase()) => true,
        [one] => single(one),
        [first, inner @ .., last] if matches!(first.kind, Kind::Function(_)) => {
            let Kind::Function(f) = &first.kind else {
                return false;
            };
            let rgb = f.eq_ignore_ascii_case("rgb") || f.eq_ignore_ascii_case("rgba");
            let number = |t: &Token| matches!(t.kind, Kind::Number(_));
            let sign = |t: &Token, c: char| match t.kind {
                Kind::Comma => c == ',',
                Kind::Delim(d) => c == d,
                _ => false,
            };
            let shape = match inner {
                [r, g, b] => [r, g, b].into_iter().all(number),
                [r, g, b, s, a] if sign(s, '/') => [r, g, b, a].into_iter().all(number),
                [r, c, g, d, b] => {
                    [r, g, b].into_iter().all(number) && sign(c, ',') && sign(d, ',')
                }
                [r, c, g, d, b, e, a] => {
                    let commas = [c, d, e].into_iter().all(|t| sign(t, ','));
                    commas && [r, g, b, a].into_iter().all(number)
                }
                _ => false,
            };
            has(COLOR) && rgb && shape && matches!(last.kind, Kind::Close(_))
        }
        all => SIDES.contains(&name) && all.len() <= 4 && all.iter().all(single),
    }
}

/// Position of a pseudo-class or pseudo-element in a selector.
fn find(text: &str, name: &str) -> Option<usize> {
    // ASCII only, so that positions are the same.
    text.to_ascii_lowercase().find(name)
}

fn near<'k>(d: Diagnostic, name: &str, known: impl Iterator<Item = &'k str>) -> Diagnostic {
    if name.len() > MAX_NAME {
        return d;
    }
    suggest(d, name, known)
}

pub(crate) struct Problem {
    pub code: &'static str,
    pub message: String,
    /// Follows from the grammar of CSS, and not from what browsers know.
    pub certain: bool,
    /// `None` for the whole declaration.
    pub span: Option<Span>,
    /// The wrong word, and those that could have been meant.
    pub typo: Option<(String, Vec<&'static str>)>,
    pub help: Option<String>,
    /// A specification has it, so that a newer browser may.
    pub planned: bool,
    /// What follows from it.
    pub note: Option<&'static str>,
    /// What to write, and where.
    pub edit: Option<(Span, String)>,
}

impl Problem {
    fn diagnostic(self, source: usize, span: Span) -> Diagnostic {
        let severity = if self.planned {
            Severity::Info
        } else {
            Severity::Warning
        };
        let mut x = Diagnostic::new(self.code, severity, self.message, source, span);
        if !self.certain {
            x = x.possible();
        }
        if let Some((wrong, right)) = &self.typo {
            x = near(x, wrong, right.iter().copied());
        }
        if let (Some(h), None) = (self.help, &x.help) {
            x = x.help(h);
        }
        if let Some(n) = self.note {
            x = x.note(n);
        }
        if self.planned {
            x = x.note("it is in a specification, so a newer browser may have it");
        }
        x
    }
}

fn problem(code: &'static str, message: String) -> Problem {
    Problem {
        code,
        message,
        certain: false,
        span: None,
        typo: None,
        help: None,
        planned: false,
        note: None,
        edit: None,
    }
}

/// What a part of a value is. `None` if nothing can be said about it.
fn kind(t: &Token) -> Option<u32> {
    Some(match &t.kind {
        Kind::Number(n) if *n == 0.0 => ZERO | NUMBER,
        Kind::Number(_) => NUMBER,
        Kind::Percentage => PERCENTAGE,
        Kind::Dimension(_, u) => match u.to_ascii_lowercase().as_str() {
            "s" | "ms" => TIME,
            "deg" | "rad" | "grad" | "turn" => ANGLE,
            "fr" => FLEX,
            "dpi" | "dpcm" | "dppx" | "x" | "hz" | "khz" | "db" | "st" => return None,
            _ => LENGTH,
        },
        Kind::Hash(..) => COLOR,
        Kind::String(_) => STRING,
        Kind::Url(_) => URL,
        Kind::Function(f) => {
            let f = f.to_ascii_lowercase();
            if f == "url" {
                return Some(URL);
            }
            return GROUPS
                .iter()
                .find(|(_, names)| names.contains(&&*f))
                .map(|g| g.0);
        }
        _ => return None,
    })
}

/// Is this the name of a color, or `currentcolor`?
pub(crate) fn is_color(word: &str) -> bool {
    COLORS.contains(&word)
}

pub(crate) fn is_color_function(name: &str) -> bool {
    let more = [
        "light-dark",
        "contrast-color",
        "device-cmyk",
        "alpha",
        "palette-mix",
    ];
    GROUPS[0].1.contains(&name) || more.contains(&name)
}

/// What is put in for `var()` can make anything valid. `\9` and `alpha()`
/// are for browsers of the past, and nobody writes them by mistake.
fn left_alone(t: &Token, src: &str) -> bool {
    match &t.kind {
        Kind::Function(f) => {
            let f = f.to_ascii_lowercase();
            f.starts_with("--")
                || SUBSTITUTES.contains(&f.as_str())
                || matches!(f.as_str(), "alpha" | "expression")
        }
        Kind::Open('{') => true,
        Kind::Ident(i) => i.eq_ignore_ascii_case("progid"),
        // An escape there is a character.
        Kind::String(_) | Kind::Url(_) => false,
        _ => t.span.of(src).contains('\\'),
    }
}

/// What is wrong with the value of a property, if none of the browsers takes it.
fn judge(
    property: &str,
    kinds: (u32, u32),
    words: &'static str,
    tokens: &[Token],
    src: &str,
) -> Option<Problem> {
    let part = judge_parts(property, kinds, words, tokens, src);
    if part.is_some() {
        return part;
    }
    let space = |t: &&Token| !matches!(t.kind, Kind::Whitespace | Kind::Comment);
    let solid: Vec<&Token> = tokens.iter().filter(space).collect();
    // All words were tried one by one.
    let word = matches!(&solid[..], [t] if matches!(t.kind, Kind::Ident(_)));
    if word || solid.iter().any(|t| left_alone(t, src)) {
        return None;
    }
    let at = grammar::misfit(property, &solid, src)?;
    let Some(t) = solid.get(at) else {
        return Some(problem(
            "UB0005",
            format!("something is missing at the end of this value of `{property}`"),
        ));
    };
    let text = t.span.of(src);
    let message = match t.kind {
        Kind::Close(_) => format!("something is missing before `{text}`, or does not belong there"),
        _ if solid.len() == 1 => format!("no tested browser accepts `{text}` for `{property}`"),
        _ => format!("no tested browser accepts `{text}` at this place in `{property}`"),
    };
    Some(Problem {
        span: Some(t.span),
        ..problem("UB0005", message)
    })
}

/// Units, and functions with what is in them, wherever they are. `top` gets the
/// parts of the value that are in no parentheses.
pub(crate) fn judge_functions<'t>(
    solid: &[&'t Token],
    src: &str,
    top: &mut Vec<&'t Token>,
) -> Option<Problem> {
    let bad = |t: &Token, message: String| Problem {
        span: Some(t.span),
        ..problem("UB0005", message)
    };
    let certain = |p: Problem| Some(Problem { certain: true, ..p });
    let text = |t: &Token| t.span.of(src);
    let mut depth = 0;
    let mut open: Vec<bool> = Vec::new();
    for (i, &t) in solid.iter().enumerate() {
        if depth == 0 {
            top.push(t);
        }
        match &t.kind {
            Kind::Dimension(_, unit) => {
                let unit = unit.to_ascii_lowercase();
                if !UNITS.contains(&unit.as_str()) {
                    let number = &text(t)[..text(t).len() - unit.len()];
                    let mut near = COMMON.iter().filter(|u| distance(u, &unit) == 1);
                    let meant = near.next().filter(|_| near.next().is_none());
                    let meant = meant.map(|u| format!("{number}{u}"));
                    let help = match &meant {
                        Some(m) => format!("did you mean `{m}`?"),
                        None => "write a unit such as `px`, `rem` or `%`".into(),
                    };
                    return Some(Problem {
                        span: Some(t.span),
                        help: Some(help),
                        edit: meant.map(|m| (t.span, m)),
                        ..problem(
                            "UB0006",
                            format!("`{}` has no unit that CSS knows", text(t)),
                        )
                    });
                }
            }
            Kind::Function(f) => {
                depth += 1;
                let name = f.to_ascii_lowercase();
                if !name.starts_with('-') && !FUNCTIONS.contains(&name.as_str()) {
                    return Some(Problem {
                        typo: Some((f.clone(), FUNCTIONS.to_vec())),
                        ..bad(t, format!("there is no function `{f}()` in CSS"))
                    });
                }
                if let Some(message) = color_function(&name, &solid[i + 1..]) {
                    return certain(bad(t, message));
                }
                open.push(MATH.contains(&name.as_str()));
                let parts = arguments(&solid[i + 1..]);
                let color = is_color_function(&name) || name.ends_with("-gradient");
                let mut hashes = parts.iter().flatten().filter(|_| color);
                if let Some(p) = hashes.find_map(|t| hexadecimal(t, src)) {
                    return Some(p);
                }
                let words = open.iter().all(|m| *m);
                if let Some((t, why, edit)) =
                    wrong_argument(&name, inside(&solid[i + 1..]), &parts, words, src)
                {
                    // There may be new words for gradients.
                    return Some(Problem {
                        edit: edit.map(|e| (t.span, e)),
                        certain: !name.ends_with("-gradient"),
                        ..bad(t, why)
                    });
                }
            }
            Kind::Open(_) => {
                depth += 1;
                open.push(open.last() != Some(&false));
            }
            Kind::Close(_) => {
                depth -= 1;
                open.pop();
            }
            _ => {}
        }
    }
    None
}

/// What is wrong with a color such as `#12345`.
fn hexadecimal(t: &Token, src: &str) -> Option<Problem> {
    let Kind::Hash(h, _) = &t.kind else {
        return None;
    };
    let digits = h.bytes().all(|b| b.is_ascii_hexdigit());
    (!digits || !matches!(h.len(), 3 | 4 | 6 | 8)).then(|| Problem {
        span: Some(t.span),
        certain: true,
        help: Some("write 3, 4, 6 or 8 hexadecimal digits".to_string()),
        ..problem("UB0005", format!("`{}` is not a color", t.span.of(src)))
    })
}

/// The same from what each part is, and not how they go together.
/// `takes` are the kinds of a value, and of the parts of one with several.
fn judge_parts(
    property: &str,
    (takes, among): (u32, u32),
    words: &'static str,
    tokens: &[Token],
    src: &str,
) -> Option<Problem> {
    let bad = |t: &Token, message: String| Problem {
        span: Some(t.span),
        ..problem("UB0005", message)
    };
    let certain = |p: Problem| Some(Problem { certain: true, ..p });
    let text = |t: &Token| t.span.of(src);
    let solid: Vec<&Token> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let Some(first) = solid.first() else {
        return certain(problem("UB0005", format!("`{property}` has no value")));
    };

    if solid.iter().any(|t| left_alone(t, src)) {
        return None;
    }

    let mut top: Vec<&Token> = Vec::new();
    if let Some(p) = judge_functions(&solid, src, &mut top) {
        return Some(p);
    }

    for (i, t) in top.iter().enumerate() {
        match &t.kind {
            // No property has one, so this is the next declaration.
            Kind::Colon => {
                let before = i.checked_sub(1).map(|i| top[i]);
                let name = before.filter(|b| matches!(b.kind, Kind::Ident(_)));
                let Some(name) = name.filter(|_| i > 1) else {
                    return certain(bad(t, "`:` cannot be in a value".into()));
                };
                let after = solid.iter().rev().find(|x| x.span.end <= name.span.start);
                return certain(Problem {
                    help: Some(format!("write `;` before `{}`", text(name))),
                    edit: after.map(|a| (Span::new(a.span.end, a.span.end), ";".to_string())),
                    ..bad(name, format!("a `;` is missing before `{}`", text(name)))
                });
            }
            Kind::Delim('!') => {
                let help = "after `!` only `important` can follow, at the end".to_string();
                let meant = match solid.last() {
                    Some(l) if matches!(&l.kind, Kind::Ident(w) if distance(&w.to_ascii_lowercase(), "important") <= 3) => {
                        Some((
                            Span::new(t.span.start, l.span.end),
                            "!important".to_string(),
                        ))
                    }
                    _ => None,
                };
                return certain(Problem {
                    help: Some(help),
                    edit: meant,
                    ..bad(t, "`!` does not belong here".into())
                });
            }
            Kind::Bad => return certain(bad(t, format!("`{}` is broken", text(t)))),
            Kind::Hash(..) => {
                if let Some(p) = hexadecimal(t, src) {
                    return Some(p);
                }
            }
            _ => {}
        }
    }

    let is = |t: &Token, list: &[&str]| match &t.kind {
        Kind::Ident(w) => list.contains(&w.to_ascii_lowercase().as_str()),
        _ => false,
    };
    let refused = |t: &Token| {
        bad(
            t,
            format!("no tested browser accepts `{}` for `{property}`", text(t)),
        )
    };
    let own = || {
        let colors = if takes & COLOR != 0 { COLORS } else { &[] };
        words.split_ascii_whitespace().chain(colors.iter().copied())
    };
    let unitless = |t: &Token| Problem {
        help: Some(format!("a length needs a unit: `{}px`", text(t))),
        edit: Some((t.span, format!("{}px", text(t)))),
        ..refused(t)
    };
    if top.len() > 1 {
        if among == 0 {
            return Some(problem(
                "UB0005",
                format!("`{property}` takes one value, and here are several"),
            ));
        }
        for pair in top.windows(2) {
            let sign = |t: &Token| matches!(t.kind, Kind::Comma | Kind::Delim(_) | Kind::Open(_));
            if among & COMMAS != 0 && !sign(pair[0]) && !sign(pair[1]) {
                // A word that the property never takes is the mistake, not the comma.
                let foreign = |t: &&Token| match &t.kind {
                    Kind::Ident(w) => {
                        let w = w.to_ascii_lowercase();
                        takes & NAMES == 0 && !w.starts_with('-') && !own().any(|x| x == w)
                    }
                    _ => false,
                };
                if let Some(t) = pair.iter().copied().find(|t| foreign(t)) {
                    return Some(Problem {
                        typo: Some((text(t).to_string(), own().collect())),
                        ..refused(t)
                    });
                }
                let before = Span::new(pair[0].span.end, pair[0].span.end);
                return Some(Problem {
                    help: Some("write a comma between the two".into()),
                    edit: Some((before, ",".into())),
                    ..bad(
                        pair[1],
                        format!("`{property}` takes several values only with commas"),
                    )
                });
            }
        }
        for t in &top {
            if among & NO_COMMA != 0 && t.kind == Kind::Comma {
                return Some(bad(t, format!("`{property}` takes no commas")));
            }
            // For fonts, it can be part of a name.
            if is(t, &["inherit", "initial", "unset"]) && !property.starts_with("font") {
                return certain(bad(t, format!("`{}` has to be the whole value", text(t))));
            }
            if kind(t).is_some_and(|k| among & k == 0) {
                let length = matches!(t.kind, Kind::Number(_)) && among & LENGTH != 0;
                return Some(if length { unitless(t) } else { refused(t) });
            }
            let word = match &t.kind {
                Kind::Ident(w) if takes & NAMES == 0 && !w.starts_with('-') => w,
                _ => continue,
            };
            // Which words go together is not known, only that this is none.
            if !is(t, KNOWN) && !is(t, WIDE) && !is(t, COLORS) {
                return Some(Problem {
                    typo: Some((word.clone(), own().collect())),
                    ..refused(t)
                });
            }
        }
        return None;
    }
    if let Kind::Ident(w) = &first.kind {
        let lower = w.to_ascii_lowercase();
        let fits = takes & NAMES != 0
            || w.starts_with('-')
            || is(first, WIDE)
            || own().any(|x| x == lower);
        return (!fits).then(|| Problem {
            typo: Some((w.clone(), own().collect())),
            ..refused(first)
        });
    }
    let kind = kind(first)?;
    if takes & kind != 0 {
        return None;
    }
    if matches!(first.kind, Kind::Number(_)) && takes & LENGTH != 0 {
        return Some(unitless(first));
    }
    Some(refused(first))
}

/// All parts of a sum in these are of one type.
const MATH: [&str; 4] = ["calc", "min", "max", "clamp"];

/// What is between the commas up to the closing parenthesis, without what is in
/// others: that counts as the parenthesis or function that opens it.
fn arguments<'t>(rest: &[&'t Token]) -> Vec<Vec<&'t Token>> {
    let mut out = vec![Vec::new()];
    let mut depth = 0;
    for &t in rest {
        match &t.kind {
            Kind::Close(_) if depth == 0 => break,
            Kind::Close(_) => depth -= 1,
            Kind::Comma if depth == 0 => out.push(Vec::new()),
            k => {
                if let (0, Some(last)) = (depth, out.last_mut()) {
                    last.push(t);
                }
                depth += usize::from(matches!(k, Kind::Function(_) | Kind::Open(_)));
            }
        }
    }
    out
}

/// Everything up to the closing parenthesis.
fn inside<'a, 't>(rest: &'a [&'t Token]) -> &'a [&'t Token] {
    let mut depth = 0;
    let end = rest.iter().position(|t| {
        match t.kind {
            Kind::Close(_) if depth == 0 => return true,
            Kind::Close(_) => depth -= 1,
            Kind::Function(_) | Kind::Open(_) => depth += 1,
            _ => {}
        }
        false
    });
    &rest[..end.unwrap_or(rest.len())]
}

/// A part of a function that no browser takes there, with what to write.
/// `words` says that the word in a sum cannot be the channel of a color.
fn wrong_argument<'t>(
    name: &str,
    whole: &[&'t Token],
    parts: &[Vec<&'t Token>],
    words: bool,
    src: &str,
) -> Option<(&'t Token, String, Option<String>)> {
    let text = |t: &Token| t.span.of(src).to_string();
    let number = |t: &Token| matches!(t.kind, Kind::Number(_));
    if name.ends_with("-gradient") {
        let known = |w: &str| [KNOWN, COLORS, WIDE].iter().any(|l| l.contains(&w));
        let wrong = parts.iter().flatten().find(
            |t| matches!(&t.kind, Kind::Ident(w) if !w.starts_with('-') && !known(&w.to_ascii_lowercase())),
        );
        if let Some(t) = wrong {
            let w = text(t).to_ascii_lowercase();
            let sides = ["to", "left", "right", "top", "bottom", "circle", "ellipse"];
            let mut near = COLORS.iter().chain(&sides).filter(|k| distance(k, &w) == 1);
            let meant = near.next().filter(|_| near.next().is_none());
            let hint = meant.map_or(String::new(), |k| format!("; perhaps `{k}` was meant"));
            let m = format!("`{w}` is no color and no direction{hint}");
            return Some((t, m, meant.map(|k| k.to_string())));
        }
    }
    if !MATH.contains(&name) {
        let unit = match name {
            "translate" | "translatex" | "translatey" | "translatez" | "translate3d" => "px",
            "rotate" | "rotatex" | "rotatey" | "rotatez" | "skew" | "skewx" | "skewy" => "deg",
            "linear-gradient" | "repeating-linear-gradient" => "deg",
            _ => return None,
        };
        // The others have colors with places, where a unit is missing, too.
        let parts = if name.ends_with("gradient") {
            &parts[..1]
        } else {
            parts
        };
        let one = |p: &Vec<&'t Token>| match p[..] {
            [t] if matches!(t.kind, Kind::Number(n) if n != 0.0) => Some(t),
            _ => None,
        };
        let t = parts.iter().find_map(one)?;
        let (written, meant) = (text(t), format!("{}{unit}", text(t)));
        let m = format!("`{written}` needs a unit in `{name}()`: `{meant}`");
        return Some((t, m, Some(meant)));
    }
    // Words first, as they say more.
    for (i, part) in parts.iter().enumerate() {
        // `clamp(1rem, 10cqi, none)`
        let open = |w: &str| name == "clamp" && i != 1 && w.eq_ignore_ascii_case("none");
        for term in part.split(|t| matches!(t.kind, Kind::Delim('+' | '-'))) {
            if let [t] = term[..]
                && let Kind::Ident(w) = &t.kind
                && words
                && !w.starts_with('-')
                && !CONSTANTS.contains(&&*w.to_ascii_lowercase())
                && !open(w)
            {
                return Some((t, format!("`{w}` cannot be part of `{name}()`"), None));
            }
        }
    }
    let (bare, sized) = mixed(whole).err()?;
    let meant = match (bare, sized) {
        ([t], [s]) if number(t) => match &s.kind {
            Kind::Dimension(..) if kind(s) != Some(LENGTH) => None,
            _ => Some(format!("{}px", text(t))),
        },
        _ => None,
    };
    let all = |t: &[&Token]| match t {
        [first, .., last] => Span::new(first.span.start, last.span.end).of(src),
        [one] => one.span.of(src),
        [] => "",
    };
    let m = format!(
        "`{}` and `{}` cannot be together in `{name}()`: one has a unit",
        all(bare),
        all(sized)
    );
    Some((bare.first()?, m, meant))
}

const CONSTANTS: [&str; 4] = ["e", "pi", "infinity", "nan"];

/// Two terms that cannot be added: a number, and something with a unit.
type Mixed<'a, 't> = (&'a [&'t Token], &'a [&'t Token]);

/// Whether a sum, or each of several with commas between, has a unit. `None` if
/// that is not known.
fn mixed<'a, 't>(all: &'a [&'t Token]) -> Result<Option<bool>, Mixed<'a, 't>> {
    let (mut bare, mut sized) = (None, None);
    let mut known = true;
    let mut from = 0;
    let mut depth = 0;
    for i in 0..=all.len() {
        let ends = match all.get(i).map(|t| &t.kind) {
            None => true,
            Some(Kind::Function(_) | Kind::Open(_)) => {
                depth += 1;
                false
            }
            Some(Kind::Close(_)) => {
                depth -= 1;
                false
            }
            Some(Kind::Comma | Kind::Delim('+' | '-')) => depth == 0,
            _ => false,
        };
        if !ends {
            continue;
        }
        let term = &all[from..i];
        from = i + 1;
        match product(term)? {
            Some(false) => bare = bare.or(Some(term)),
            Some(true) => sized = sized.or(Some(term)),
            None => known = false,
        }
    }
    match (bare, sized) {
        (Some(b), Some(s)) => Err((b, s)),
        (_, s) => Ok(known.then_some(s.is_some())),
    }
}

fn product<'a, 't>(term: &'a [&'t Token]) -> Result<Option<bool>, Mixed<'a, 't>> {
    let mut units = 0;
    let mut i = 0;
    // `None` at the beginning, then the sign before a factor.
    let mut sign = None;
    while i < term.len() {
        let mut next = i + 1;
        let unit = match &term[i].kind {
            Kind::Number(_) => false,
            Kind::Dimension(..) | Kind::Percentage => true,
            Kind::Ident(w) if CONSTANTS.contains(&&*w.to_ascii_lowercase()) => false,
            Kind::Open('(') | Kind::Function(_) => {
                let mut depth = 0;
                let close = term[i..].iter().position(|t| {
                    match t.kind {
                        Kind::Open(_) | Kind::Function(_) => depth += 1,
                        Kind::Close(_) => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                });
                let Some(close) = close else { return Ok(None) };
                next = i + close + 1;
                let sum = match &term[i].kind {
                    Kind::Function(f) => MATH.contains(&&*f.to_ascii_lowercase()),
                    _ => true,
                };
                if !sum {
                    return Ok(None);
                }
                match mixed(&term[i + 1..i + close])? {
                    Some(unit) => unit,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        if unit && sign == Some('/') {
            return Ok(None);
        }
        units += usize::from(unit);
        i = next;
        match term.get(i).map(|t| &t.kind) {
            Some(Kind::Delim(c @ ('*' | '/'))) => sign = Some(*c),
            None => return Ok((units < 2).then_some(units == 1)),
            _ => return Ok(None),
        }
        i += 1;
    }
    Ok(None)
}

/// What makes a color such as `rgb(…)` invalid, in its simple forms. `rest` is
/// what follows the opening parenthesis.
fn color_function(name: &str, rest: &[&Token]) -> Option<String> {
    let commas = matches!(name, "rgb" | "rgba" | "hsl" | "hsla");
    if !commas && !matches!(name, "hwb" | "lab" | "lch" | "oklab" | "oklch") {
        return None;
    }
    let (mut parts, mut separated, mut alpha) = (0, false, 0);
    for t in rest {
        let part = match &t.kind {
            Kind::Close(_) => break,
            Kind::Ident(w) if w.eq_ignore_ascii_case("from") && parts == 0 => return None,
            Kind::Ident(w) if !w.eq_ignore_ascii_case("none") => {
                return Some(format!("`{w}` cannot be part of `{name}()`"));
            }
            // `calc()` and the like.
            Kind::Function(_) | Kind::Open(_) => return None,
            Kind::Comma => {
                separated = true;
                false
            }
            Kind::Delim('/') => {
                alpha = 1;
                false
            }
            _ => true,
        };
        parts += usize::from(part);
    }
    let fits = parts == 3 + alpha || (separated && commas && parts == 4);
    (!fits).then(|| format!("`{name}()` needs three numbers, and perhaps one for opacity"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_syntax::parse;

    fn found(css: &str) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        check(
            0,
            css,
            &parse(css),
            &["recipe", "variant", "slot"],
            &mut out,
        );
        out
    }

    fn one(css: &str) -> (&'static str, String) {
        let list = found(css);
        assert_eq!(list.len(), 1, "{css}: {list:#?}");
        (list[0].code, list[0].help.clone().unwrap_or_default())
    }

    #[test]
    fn data_is_sorted() {
        assert!(PROPERTIES.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(PROPERTIES.iter().all(|p| (p.3 as usize) < WORDS.len()));
    }

    #[test]
    fn the_part_that_does_not_fit() {
        for (value, at) in [
            ("border: 1px center red", "`center` at this place"),
            ("margin: 1px 2px 3px 4px 5px", "`5px` at this place"),
            ("flex: 1 1 0 9", "`9` at this place"),
            ("z-index: 1.5", "`1.5` for `z-index`"),
        ] {
            let list = found(&format!(".a {{ {value} }}"));
            assert_eq!(list.len(), 1, "{value}: {list:#?}");
            assert!(list[0].message.contains(at), "{value}: {}", list[0].message);
        }
    }

    #[test]
    fn mistakes() {
        for (declaration, code, help) in [
            (
                "backgroud-color: red",
                "UB0004",
                "did you mean `background-color`?",
            ),
            ("colr: red", "UB0004", "did you mean `color`?"),
            ("display: banana", "UB0005", ""),
            ("display: flx", "UB0005", "did you mean `flex`?"),
            ("position: Stiky", "UB0005", "did you mean `sticky`?"),
            ("color: 12px", "UB0005", ""),
            ("color: rde", "UB0005", "did you mean `red`?"),
            (
                "color: #ggg",
                "UB0005",
                "write 3, 4, 6 or 8 hexadecimal digits",
            ),
            (
                "color: #12345",
                "UB0005",
                "write 3, 4, 6 or 8 hexadecimal digits",
            ),
            ("color: rgb(hello)", "UB0005", ""),
            ("color: rgb(1 2)", "UB0005", ""),
            ("color:", "UB0005", ""),
            (
                "width: 20abc",
                "UB0006",
                "write a unit such as `px`, `rem` or `%`",
            ),
            ("width: calc(1px + 2pxx)", "UB0006", "did you mean `2px`?"),
            (
                "width: 2rm",
                "UB0006",
                "write a unit such as `px`, `rem` or `%`",
            ),
            (
                "border: 1 solid red",
                "UB0005",
                "a length needs a unit: `1px`",
            ),
            ("transition: left 100 ease", "UB0005", ""),
            ("color: red blue", "UB0005", ""),
            ("right: \"a\"", "UB0005", ""),
            ("margin: 1px url(a.png)", "UB0005", ""),
            ("border-color: cubic-bezier(0, 0, 1, 1)", "UB0005", ""),
            ("color: red top: 0", "UB0005", "write `;` before `top`"),
            ("color: red :top", "UB0005", ""),
            ("width: calc(100% - 5)", "UB0005", ""),
            ("width: min(3, 10px)", "UB0005", ""),
            ("transform: rotate(5)", "UB0005", ""),
            ("transform-origin: calc(100% - center)", "UB0005", ""),
            ("padding: inherit 0", "UB0005", ""),
            ("margin: calc((1rem * 1.5 + 1) * 7)", "UB0005", ""),
            ("height: calc(2 / 2 + 1rem)", "UB0005", ""),
            ("border-left: -1px", "UB0005", ""),
            ("margin: 1px 1px 1px 1px 1px", "UB0005", ""),
            (
                "text-decoration: overline double underline red red",
                "UB0005",
                "",
            ),
            (
                "background: linear-gradient(red, #12345)",
                "UB0005",
                "write 3, 4, 6 or 8 hexadecimal digits",
            ),
            ("background: linear-gradient(45, red, blue)", "UB0005", ""),
            (
                "background: linear-gradient(to tp, red, blue)",
                "UB0005",
                "",
            ),
            ("transform: scale(1), scale(2)", "UB0005", ""),
            (
                "background-image: url(a) url(b)",
                "UB0005",
                "write a comma between the two",
            ),
            // The word is the mistake, and not a comma that is missing.
            (
                "transition-timing-function: eas linear",
                "UB0005",
                "did you mean `ease`?",
            ),
            ("width: 20", "UB0005", "a length needs a unit: `20px`"),
            ("margin: 0 12", "UB0005", "a length needs a unit: `12px`"),
            ("padding: red", "UB0005", ""),
            ("border: 1px sold red", "UB0005", "did you mean `solid`?"),
            ("transform: rotat(4deg)", "UB0005", "did you mean `rotate`?"),
            (
                "color: red !importnt",
                "UB0005",
                "after `!` only `important` can follow, at the end",
            ),
        ] {
            let got = one(&format!(".a {{ {declaration} }}"));
            assert_eq!(got, (code, help.to_string()), "{declaration}");
        }
    }

    #[test]
    fn whatever_may_be_right_is_left_alone() {
        for declaration in [
            "--anything: banana 20abc #ggg",
            "color: var(--x) banana",
            "width: env(safe-area-inset-top)",
            "width: --double(2abc)",
            "display: -ms-flexbox",
            "-ms-made-up: 4",
            "-moz-text-size-adjust: 100%",
            "-webkit-box-orient: vertical",
            "display: INLINE-Block",
            "margin: 0 auto",
            "width: calc((100% - 5px) * 2 + 1em / 3)",
            "width: calc(pi * 1px + 2px)",
            "width: calc(1px * (2 + 3) - (1em + 2%) / 2)",
            "width: calc(1px / 1em * 1px + 2px)",
            "line-height: calc(1px / 1em + 2)",
            "color: rgb(from red calc(r + 1) g b)",
            "background: linear-gradient(in oklch longer hue, #000, Red 1px 2px)",
            "background: radial-gradient(closest-side at left 1px top 2px, red, blue)",
            "background: conic-gradient(from 1deg at 1px 2px, var(--a), blue)",
            "transform: rotate(0) translate(0, 1px) scale(2)",
            "font-family: Foo inherit",
            "content: '\\f101'",
            "margin: 0 0 0",
            "line-height: 1.5",
            "flex: 1 1 0",
            "flex: 1 2 10px",
            "opacity: .5",
            "animation: 1s banana",
            "will-change: banana",
            "grid-area: banana",
            "font: 12px/1.5 Banana, serif",
            "grid-template-columns: [full] 1fr [end]",
            "color: rgb(from red r g b / 50%)",
            "color: rgb(1 2 3 / 50%)",
            "color: rgba(1, 2, 3, .5)",
            "color: hsl(none 50% 50%)",
            "color: rgb(calc(1 + 2) 2 3)",
            "color: Canvas",
            "all: unset",
            "width: 100px\\9",
            "filter: alpha(opacity=50)",
            "filter: progid:DXImageTransform.Microsoft.gradient(startColorstr='#1', endColorstr='#2')",
            "background: url(a.png) no-repeat 1px 2px / cover",
            "height: 100dvh",
            "width: 1Q",
        ] {
            let list = found(&format!(".a {{ {declaration} }}"));
            assert!(list.is_empty(), "{declaration}: {list:#?}");
        }
    }

    #[test]
    fn only_where_properties_of_elements_are() {
        for css in [
            "@font-face { src: url(a); font-display: swap; ascent-override: 90% }",
            "@property --x { syntax: '*'; inherits: false }",
            "@page { size: A4; @top-left { content: 'x' } }",
            "@counter-style x { system: cyclic; symbols: a }",
            "@supports (made-up: 1) { .a { made-up: 1 } }",
            "@media print { .a { color: red } }",
            "@keyframes x { from { top: 0 } 50% { top: 1px } }",
            "@-custom x;",
            "@recipe a { top: 0; @variant b(c) { top: 1px } }",
        ] {
            assert!(found(css).is_empty(), "{css}: {:#?}", found(css));
        }
        assert_eq!(one("@media print { .a { colr: red } }").0, "UB0004");
        assert_eq!(one("@keyframes x { to { colr: red } }").0, "UB0004");
        assert_eq!(
            one(".a { @media print { &:hover { colr: red } } }").0,
            "UB0004"
        );
        assert_eq!(one("@recipe a { @variant b(c) { colr: red } }").0, "UB0004");
        assert_eq!(
            one("@meda print { }"),
            ("UB0008", "did you mean `media`?".into())
        );
    }

    #[test]
    fn values_and_features_of_today() {
        for css in [
            "a{width: clamp(1rem, 10cqi, none)}",
            "a{clip-path: shape(from 0 0, line to 1px 1px)}",
            "a{offset-path: shape(from 0 0, line to 1px 1px)}",
            "a{background-image: light-dark(none, url(b.png))}",
            "a{background: linear-gradient(red, blue) border-box text}",
            "a{list-style-type: symbols('*' '+')}",
            "a{clip-path: ellipse(closest-side 20% at 30% 40%)}",
            "a{position-try-fallbacks: flip-y flip-x}",
            "a{animation-range: scroll 10%}",
            "a{container-type: inline-size scroll-state}",
            "a{initial-letter: 2 drop}",
            "a{display: inline grid-lanes}",
            "a{background-blend-mode: plus-lighter}",
            "a{clip-path: polygon(round 5px, 0 0, 10px 10px, 0 100%)}",
            "a{display: inline math}",
            "a{scroll-marker-group: after links}",
            "a{container-type: size anchored}",
            "a{width: calc-mix(50%, 1px, 2px)}",
            "a{text-decoration-skip: ink}",
            "a::selection:window-inactive{color: red}",
            "@media (display-mode: window-controls-overlay) or (device-posture: folded){}",
            "@media (min--moz-device-pixel-ratio: 1.5){}",
        ] {
            let list = found(css);
            assert!(list.is_empty(), "{css}: {list:#?}");
        }
        for css in [
            "a{width: clamp(1rem, none, 2rem)}",
            "a{width: min(1rem, none)}",
            "a{display: inline grid-lane}",
            "a{container-type: inline-size scroll}",
        ] {
            assert_eq!(found(css).len(), 1, "{css}");
        }
    }

    #[test]
    fn what_other_tools_replace() {
        for css in [
            "@value primary: red; @value a, b as c from './x.css'; a{color: primary; margin: c}",
            "@value md from './x.css'; @media md{a{color: red}}",
            ":export{ gap: primaryGap; Other: 1 } :import('./x.css'){ a: b } a{color: red}",
            "@media (width >= theme(--breakpoint-sm)){}",
        ] {
            let mut list = found(css);
            // Whoever checks a whole project knows this at-rule.
            list.retain(|d| d.code != "UB0008");
            assert!(list.is_empty(), "{css}: {list:#?}");
        }
        let list = found("@value primary: red; a{color: primry}");
        assert!(list.iter().any(|d| d.code == "UB0005"));
    }

    #[test]
    fn what_every_browser_takes() {
        for (name, value, want) in [
            ("width", "10px", true),
            ("width", "stretch", false),
            ("width", "-moz-available", false),
            ("width", "calc(1px + 2cqw)", true),
            ("width", "calc-size(auto, size)", false),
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
    fn declarations_by_themselves() {
        for (name, value, want) in [
            ("display", "flex", Tri::Yes),
            ("display", "flx", Tri::Unknown),
            ("colr", "red", Tri::Unknown),
            ("color", "rgb(hello)", Tri::No),
            ("color", "", Tri::No),
            ("color", "var(--x) flx", Tri::Yes),
            ("--x", "", Tri::Yes),
            ("-ms-x", "y", Tri::Yes),
        ] {
            assert_eq!(accepted(name, value), want, "{name}: {value}");
        }
    }

    #[test]
    fn selectors() {
        assert_eq!(
            one(".a:hvoer {}"),
            ("UB0007", "did you mean `hover`?".into())
        );
        assert_eq!(
            one(".a::befor {}"),
            ("UB0007", "did you mean `before`?".into())
        );
        assert_eq!(one(".a { &:hvoer {} }").0, "UB0007");
        assert_eq!(one(".a.. {}").0, "UB0007");
        for ok in [
            ".a:before, .a::after, .a:first-line {}",
            ".a::-webkit-scrollbar, .a:-moz-any(b) {}",
            ".a::-webkit-scrollbar-thumb:window-inactive {}",
            ".a:has(> b:nth-child(2n of .c)):not(:popover-open) {}",
            "::view-transition-old(root) {}",
            "@keyframes x { 0%, 50% {} }",
            ".a { > b {} & + & {} }",
            "::part(x):hover, :host(.a) ::slotted(b), :state(x) {}",
        ] {
            assert!(found(ok).is_empty(), "{ok}: {:#?}", found(ok));
        }
        let planned = found(".a:local-link {}");
        assert_eq!((planned.len(), planned[0].severity), (1, Severity::Info));
    }

    #[test]
    fn the_same_mistake_is_reported_once() {
        let css = ".a { colr: red }".repeat(6);
        let list = found(&css);
        assert_eq!((list.len(), list[0].labels.len()), (1, 3));
        assert_eq!(list[0].said().last().unwrap(), "and in 3 more places");
    }
}
