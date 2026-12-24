//! Names and values that browsers discard. What each property takes was asked
//! of real ones (`tools/gen-validity.mjs`), so a finding means that none of
//! them accepts it, and what cannot be judged is left alone. A newer browser may
//! accept more, which is why most findings are only possible.

use crate::diagnostic::{Diagnostic, Edit, Fix, Severity, distance, suggest};
use crate::matching::unknown_pseudos;
use crate::validity_data::{
    AT_RULES, COLORS, FUNCTIONS, KNOWN, PROPERTIES, PSEUDO_CLASSES, PSEUDO_ELEMENTS, SPECIFIED,
    SPECIFIED_PSEUDOS, UNITS, WIDE, WORDS,
};
use crate::{at_rules, conditions};
use std::collections::HashMap;
use ubis_cascade::Tri;
use ubis_cascade::property::write_set;
use ubis_syntax::{
    Declaration, Item, Kind, Sheet, Span, Token, lex, normalize, selector::parse_list,
};

/// The kinds of a value, as bits in [`PROPERTIES`].
const NUMBER: u16 = 1;
const LENGTH: u16 = 1 << 1;
const PERCENTAGE: u16 = 1 << 2;
const TIME: u16 = 1 << 3;
const ANGLE: u16 = 1 << 4;
const FLEX: u16 = 1 << 5;
const COLOR: u16 = 1 << 6;
const STRING: u16 = 1 << 7;
const URL: u16 = 1 << 8;
const ZERO: u16 = 1 << 9;
/// Takes names that authors choose, so no word is wrong.
const NAMES: u16 = 1 << 10;
/// Takes several lengths, and nowhere a number.
const LENGTHS: u16 = 1 << 11;

/// Functions that put in something else, which is not known here.
const SUBSTITUTES: [&str; 5] = ["var", "env", "attr", "if", "inherit"];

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
    };
    c.items(&sheet.items, Place::Rules, ours, &mut Vec::new());
    out.extend(c.found);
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

impl<'a> Checker<'a> {
    /// `tested` are the conditions of the `@supports` around: whoever asks
    /// knows that not every browser takes it.
    fn items(&mut self, items: &'a [Item], place: Place, ours: &[&str], tested: &mut Vec<&'a str>) {
        for item in items {
            match item {
                Item::Declaration(d) if place == Place::Style => {
                    if self.keyframe && d.important {
                        let p = at_rules::important(d, self.src);
                        self.problems(vec![p]);
                    }
                    let asked = |t: &&str| t.to_ascii_lowercase().contains(&d.name);
                    if !d.name.starts_with("--") && !tested.iter().any(asked) {
                        self.declaration(d);
                    }
                }
                Item::Style(r) => {
                    // One with a `;` in it is reported as broken syntax.
                    let broken = self.sheet.tokens[r.prelude_tokens.clone()]
                        .iter()
                        .any(|t| t.kind == Kind::Semicolon);
                    if matches!(place, Place::Rules | Place::Style) && !broken {
                        self.selector(r.prelude, place == Place::Style);
                    }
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
                }
                Item::At(r) => {
                    let name = r.name.as_str();
                    if matches!(place, Place::Rules | Place::Style) {
                        let text = r.prelude.of(self.src);
                        self.problems(conditions::check(name, text, r.prelude.start));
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
                    let outer = self.recipe;
                    self.recipe |= name == "recipe" && inner == Place::Style;
                    self.items(&r.items, inner, ours, tested);
                    self.recipe = outer;
                }
                _ => {}
            }
        }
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

    fn selector(&mut self, prelude: Span, nested: bool) {
        let text = prelude.of(self.src);
        // Any parent will do: only the names are looked at.
        let parent = nested.then(|| parse_list(".x", None).unwrap_or_default());
        let source = self.source;
        let list = match parse_list(text, parent.as_deref()) {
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
        let (_, takes, words) = PROPERTIES[i];
        let tokens = &self.sheet.tokens[d.value_tokens.clone()];
        let Some(mut problem) = judge(&d.name, takes, WORDS[words as usize], tokens, self.src)
        else {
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
                WORDS[PROPERTIES[i].2 as usize]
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
    let (_, takes, words) = PROPERTIES[i];
    match judge(
        name,
        takes,
        WORDS[words as usize],
        &lex(value).tokens,
        value,
    ) {
        None => Tri::Yes,
        Some(p) if p.certain => Tri::No,
        Some(_) => Tri::Unknown,
    }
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
    let (_, takes, words) = PROPERTIES[i];
    let has = |kind: u16| takes & kind != 0;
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

/// What is wrong with the value of a property, if none of the browsers takes it.
fn judge(
    property: &str,
    takes: u16,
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

    // What is put in for `var()` can make anything valid. `\9` and `alpha()`
    // are for browsers of the past, and nobody writes them by mistake.
    let left_alone = |t: &&Token| match &t.kind {
        Kind::Function(f) => {
            let f = f.to_ascii_lowercase();
            f.starts_with("--")
                || SUBSTITUTES.contains(&f.as_str())
                || matches!(f.as_str(), "alpha" | "expression")
        }
        Kind::Open('{') => true,
        Kind::Ident(i) => i.eq_ignore_ascii_case("progid"),
        _ => text(t).contains('\\'),
    };
    if solid.iter().any(left_alone) {
        return None;
    }

    // Parts of the value that are in no parentheses.
    let mut top: Vec<&Token> = Vec::new();
    let mut depth = 0;
    for (i, &t) in solid.iter().enumerate() {
        if depth == 0 {
            top.push(t);
        }
        match &t.kind {
            Kind::Dimension(_, unit) => {
                let unit = unit.to_ascii_lowercase();
                if !UNITS.contains(&unit.as_str()) {
                    return Some(Problem {
                        span: Some(t.span),
                        help: Some("write a unit such as `px`, `rem` or `%`".into()),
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
            }
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
    }

    for t in &top {
        match &t.kind {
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
            Kind::Hash(h, _) => {
                let digits = h.bytes().all(|b| b.is_ascii_hexdigit());
                if !digits || !matches!(h.len(), 3 | 4 | 6 | 8) {
                    let help = "write 3, 4, 6 or 8 hexadecimal digits".to_string();
                    return certain(Problem {
                        help: Some(help),
                        ..bad(t, format!("`{}` is not a color", text(t)))
                    });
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
        for t in &top {
            let word = match &t.kind {
                Kind::Number(n) if *n != 0.0 && takes & LENGTHS != 0 => return Some(unitless(t)),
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
    let kind = match &first.kind {
        Kind::Ident(w) => {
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
        _ => return None,
    };
    if takes & kind != 0 {
        return None;
    }
    if matches!(first.kind, Kind::Number(_)) && takes & LENGTH != 0 {
        return Some(unitless(first));
    }
    Some(refused(first))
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
        assert!(PROPERTIES.iter().all(|p| (p.2 as usize) < WORDS.len()));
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
            (
                "width: calc(1px + 2pxx)",
                "UB0006",
                "write a unit such as `px`, `rem` or `%`",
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
            "margin: 0 0 0",
            "line-height: 1.5",
            "flex: 1 1 0",
            "flex: 1 2 10px",
            "opacity: .5",
            "animation: spin 1s banana",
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
