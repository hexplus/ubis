use crate::{Kind, Token, lex, normalize};
use ubis_cascade::Tri;
use ubis_cascade::condition::{Condition, Term};

/// Features that have exactly one value at any time, so that two different
/// values exclude each other. (`any-hover` and `any-pointer` do not qualify.)
const DISCRETE: [&str; 9] = [
    "prefers-color-scheme",
    "prefers-reduced-motion",
    "prefers-contrast",
    "prefers-reduced-transparency",
    "orientation",
    "forced-colors",
    "hover",
    "pointer",
    "scripting",
];

/// `name` is the at-rule name, `prelude` its source text.
pub fn parse_condition(name: &str, prelude: &str) -> Condition {
    let text = format!("@{name} {}", normalize(prelude));
    let terms = if name == "media" {
        media_terms(prelude)
    } else {
        None
    };
    Condition { text, terms }
}

fn media_terms(prelude: &str) -> Option<Vec<Term>> {
    let tokens: Vec<Token> = lex(prelude)
        .tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let mut terms = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i].kind {
            Kind::Ident(s) => match s.to_ascii_lowercase().as_str() {
                "and" | "all" | "only" => {}
                t @ ("print" | "screen") => {
                    terms.push(Term::Discrete {
                        feature: "type".into(),
                        value: t.into(),
                    });
                }
                _ => return None, // not, or, unknown media types
            },
            Kind::Open('(') => {
                let close = (i..tokens.len()).find(|k| tokens[*k].kind == Kind::Close(')'))?;
                terms.push(feature(&tokens[i + 1..close])?);
                i = close;
            }
            _ => return None, // comma lists and anything newer
        }
        i += 1;
    }
    Some(terms)
}

fn feature(t: &[Token]) -> Option<Term> {
    // `(name: value)`
    if let [
        Token {
            kind: Kind::Ident(name),
            ..
        },
        Token {
            kind: Kind::Colon, ..
        },
        value,
    ] = t
    {
        let name = name.to_ascii_lowercase();
        if DISCRETE.contains(&name.as_str()) {
            let Kind::Ident(v) = &value.kind else {
                return None;
            };
            return Some(Term::Discrete {
                feature: name,
                value: v.to_ascii_lowercase(),
            });
        }
        let (n, unit) = length(&value.kind)?;
        let bound = Some((n, true));
        let (feature, low, high) = match name.as_str() {
            "min-width" | "min-height" => (&name[4..], bound, None),
            "max-width" | "max-height" => (&name[4..], None, bound),
            "width" | "height" => (&name[..], bound, bound),
            _ => return None,
        };
        return Some(Term::Range {
            feature: feature.into(),
            unit,
            low,
            high,
        });
    }
    // `(width >= 40px)`; chained and reversed ranges stay opaque.
    let [
        Token {
            kind: Kind::Ident(name),
            ..
        },
        ops @ ..,
        value,
    ] = t
    else {
        return None;
    };
    let name = name.to_ascii_lowercase();
    if name != "width" && name != "height" {
        return None;
    }
    let (n, unit) = length(&value.kind)?;
    let ops: Vec<char> = ops
        .iter()
        .map(|t| if let Kind::Delim(c) = t.kind { c } else { '?' })
        .collect();
    let (low, high) = match ops[..] {
        ['>'] => (Some((n, false)), None),
        ['>', '='] => (Some((n, true)), None),
        ['<'] => (None, Some((n, false))),
        ['<', '='] => (None, Some((n, true))),
        ['='] => (Some((n, true)), Some((n, true))),
        _ => return None,
    };
    Some(Term::Range {
        feature: name,
        unit,
        low,
        high,
    })
}

fn length(k: &Kind) -> Option<(f64, String)> {
    match k {
        Kind::Dimension(n, u) => Some((*n, u.to_ascii_lowercase())),
        _ => None,
    }
}

/// Features with a fixed set of values, of which one holds at any time, and
/// the value for which `(feature)` alone is false. Every browser knows these;
/// `tests/browser/explain.test.mjs` checks that.
const FEATURES: [(&str, &[&str], &str); 8] = [
    ("prefers-color-scheme", &["light", "dark"], ""),
    (
        "prefers-reduced-motion",
        &["no-preference", "reduce"],
        "no-preference",
    ),
    (
        "prefers-contrast",
        &["no-preference", "more", "less", "custom"],
        "no-preference",
    ),
    ("orientation", &["portrait", "landscape"], ""),
    ("forced-colors", &["none", "active"], "none"),
    ("hover", &["none", "hover"], "none"),
    ("pointer", &["none", "coarse", "fine"], "none"),
    ("scripting", &["none", "initial-only", "enabled"], "none"),
];

/// What is known about the browser, its window, and the containers around the
/// element. The rest is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Environment {
    /// `screen` or `print`.
    medium: Option<String>,
    /// In pixels.
    width: Option<f64>,
    height: Option<f64>,
    features: Vec<(&'static str, String)>,
    /// There is no container for the element.
    uncontained: bool,
    containers: Vec<Container>,
    /// Tests of `@supports`, as [`tidy`] writes them, and their results.
    supports: Vec<(String, bool)>,
    /// The result of all others.
    modern: bool,
}

/// What a query without a name, or with this one, finds around the element.
#[derive(Clone, Debug, Default, PartialEq)]
struct Container {
    name: Option<String>,
    /// Axis, size and unit, which is `px`, `em` or `rem`. How long the last two
    /// are depends on the page.
    sizes: Vec<(String, f64, &'static str)>,
    /// Custom properties: whether the value is this one, or, without a value,
    /// whether there is any.
    styles: Vec<(String, Option<String>, bool)>,
}

const AXES: [&str; 4] = ["width", "height", "inline-size", "block-size"];

impl Environment {
    /// Add `width: 800px`, `prefers-color-scheme: dark` or `print`.
    pub fn add(&mut self, text: &str) -> Result<(), String> {
        let tokens = significant(text);
        let kinds: Vec<&Kind> = tokens.iter().map(|t| &t.kind).collect();
        let (name, value) = match kinds[..] {
            [Kind::Ident(t)] if is_medium(t) => {
                self.medium = Some(t.to_ascii_lowercase());
                return Ok(());
            }
            [Kind::Ident(name), Kind::Colon, value] => (name.to_ascii_lowercase(), value),
            _ => {
                return Err(format!(
                    "expected something like `width: 800px`, `prefers-color-scheme: dark` or `print`, got `{text}`"
                ));
            }
        };
        if name == "width" || name == "height" {
            let n = pixels(value).filter(|n| *n >= 0.0).ok_or(format!(
                "expected a length in px, em, rem or in, got `{text}`"
            ))?;
            let place = if name == "width" {
                &mut self.width
            } else {
                &mut self.height
            };
            *place = Some(n);
            return Ok(());
        }
        let Some((name, values, _)) = FEATURES.iter().find(|f| f.0 == name) else {
            let names: Vec<&str> = FEATURES.iter().map(|f| f.0).collect();
            return Err(format!(
                "`{name}` cannot be given; these can: width, height, {}",
                names.join(", ")
            ));
        };
        let value = match value {
            Kind::Ident(v) => v.to_ascii_lowercase(),
            _ => String::new(),
        };
        if !values.contains(&value.as_str()) {
            return Err(format!("`{name}` is one of: {}", values.join(", ")));
        }
        self.features.retain(|f| f.0 != *name);
        self.features.push((name, value));
        Ok(())
    }

    /// Add `width: 400px`, `card width: 400px`, `card`, or `none`: the size of
    /// the container that queries find, with or without a name. Or a custom
    /// property there, as in `style(--tone: loud)`, `card style(--tone)` or
    /// `not style(--tone: loud)`.
    pub fn add_container(&mut self, text: &str) -> Result<(), String> {
        let wrong = || {
            format!(
                "expected something like `width: 400px`, `card width: 400px`, `style(--name: value)` or `none`, got `{text}`"
            )
        };
        let tokens = significant(text);
        if let Some(at) = tokens.iter().position(is_style) {
            let (name, on) = match tokens[..at].iter().map(|t| &t.kind).collect::<Vec<_>>()[..] {
                [] => (None, true),
                [Kind::Ident(n)] if n.eq_ignore_ascii_case("not") => (None, false),
                [Kind::Ident(name)] => (Some(name), true),
                [Kind::Ident(n), Kind::Ident(name)] if n.eq_ignore_ascii_case("not") => {
                    (Some(name), false)
                }
                [Kind::Ident(name), Kind::Ident(n)] if n.eq_ignore_ascii_case("not") => {
                    (Some(name), false)
                }
                _ => return Err(wrong()),
            };
            let mut open = 0;
            let close = tokens[at..].iter().position(|t| {
                open += match t.kind {
                    Kind::Open(_) | Kind::Function(_) => 1,
                    Kind::Close(_) => -1,
                    _ => 0,
                };
                open == 0
            });
            let inner = match close.map(|c| at + c) {
                Some(c) if c + 1 == tokens.len() => &tokens[at + 1..c],
                _ => return Err(wrong()),
            };
            let (property, value) = custom(inner, text).ok_or_else(wrong)?;
            let c = self.container(name.cloned());
            c.styles.push((property, value, on));
            return Ok(());
        }
        let kinds: Vec<&Kind> = tokens.iter().map(|t| &t.kind).collect();
        let (name, size) = match kinds[..] {
            [Kind::Ident(n)] if n.eq_ignore_ascii_case("none") => {
                self.uncontained = true;
                return Ok(());
            }
            [Kind::Ident(name)] => (Some(name), None),
            [Kind::Ident(axis), Kind::Colon, value] => (None, Some((axis, value))),
            [Kind::Ident(name), Kind::Ident(axis), Kind::Colon, value] => {
                (Some(name), Some((axis, value)))
            }
            _ => return Err(wrong()),
        };
        let size = match size {
            None => None,
            Some((axis, value)) => {
                let axis = axis.to_ascii_lowercase();
                if !AXES.contains(&axis.as_str()) {
                    return Err(format!("`{axis}` is not one of: {}", AXES.join(", ")));
                }
                let (n, unit) = measured(value).filter(|m| m.0 >= 0.0).ok_or(format!(
                    "expected a length in px, em, rem or in, got `{text}`"
                ))?;
                Some((axis, n, unit.unwrap_or("px")))
            }
        };
        self.container(name.cloned()).sizes.extend(size);
        Ok(())
    }

    fn container(&mut self, name: Option<String>) -> &mut Container {
        let at = match self.containers.iter().position(|c| c.name == name) {
            Some(i) => i,
            None => {
                self.containers.push(Container {
                    name,
                    ..Container::default()
                });
                self.containers.len() - 1
            }
        };
        &mut self.containers[at]
    }

    /// Like `style(--name: value)` in [`Environment::add_container`], for the
    /// element that queries without a name find, unless something is said about
    /// this property already.
    pub fn add_style(&mut self, property: &str, value: Option<&str>, on: bool) {
        let c = self.container(None);
        if !c.styles.iter().any(|s| s.0 == property) {
            let value = value.map(str::to_string);
            c.styles.push((property.to_string(), value, on));
        }
    }

    /// The selectors that the browser is said to know, or not to.
    pub fn selectors(&self) -> impl Iterator<Item = (&str, bool)> {
        self.supports.iter().filter_map(|(test, on)| {
            let inner = test.strip_prefix("selector(")?.strip_suffix(')')?;
            Some((inner, *on))
        })
    }

    /// Does the browser support whatever is not mentioned?
    pub fn modern(&self) -> bool {
        self.modern
    }

    /// Add `display: grid`, `not selector(:has(a))`, or `all` for whatever is
    /// not mentioned.
    pub fn add_supports(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("all") {
            self.modern = true;
            return Ok(());
        }
        let (on, mut test) = match text.split_once(char::is_whitespace) {
            Some((w, rest)) if w.eq_ignore_ascii_case("not") => (false, rest.trim()),
            _ => (true, text),
        };
        if let Some(inner) = test.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            test = inner;
        }
        if !is_test(&significant(test)) {
            return Err(format!(
                "expected something like `display: grid`, `not display: grid`, `selector(:has(a))` or `all`, got `{text}`"
            ));
        }
        self.supports.push((tidy(test), on));
        Ok(())
    }

    fn feature(&self, name: &str) -> Option<&str> {
        if name == "orientation"
            && let (Some(w), Some(h)) = (self.width, self.height)
        {
            return Some(if h >= w { "portrait" } else { "landscape" });
        }
        let found = self.features.iter().find(|f| f.0 == name);
        found.map(|f| f.1.as_str())
    }
}

/// Does `@media` with this prelude apply? Whatever is not understood is
/// unknown, also where browsers would call it false.
pub fn evaluate(prelude: &str, given: &Environment) -> Tri {
    let tokens = significant(prelude);
    if tokens.is_empty() {
        return Tri::Yes;
    }
    any(&tokens, |t| query(t, given))
}

/// Does `@container` with this prelude apply? `horizontal`: the width of a
/// container is its `inline-size`. `registered`: some custom properties have a
/// syntax, so that values can be equal that are written in different ways.
pub fn evaluate_container(
    prelude: &str,
    given: &Environment,
    horizontal: bool,
    registered: bool,
) -> Tri {
    any(&significant(prelude), |t| {
        let name = match t.first().map(|t| &t.kind) {
            Some(Kind::Ident(n)) if !n.eq_ignore_ascii_case("not") => Some(n),
            _ => None,
        };
        // Every element can be asked for its styles, if nothing else is asked.
        let styles = t.iter().any(is_style);
        let only_styles = styles && name.is_none() && !sizes_too(t);
        if given.uncontained && !only_styles {
            return Tri::No; // not even with `not`
        }
        // Names are told apart by case.
        let Some(found) = given.containers.iter().find(|c| c.name.as_ref() == name) else {
            return Tri::Unknown;
        };
        let rest = &t[usize::from(name.is_some())..];
        if rest.is_empty() {
            return if name.is_some() {
                Tri::Yes
            } else {
                Tri::Unknown
            };
        }
        let reader = Reader {
            test: &|t| match is_style(&t[0]) {
                // Which element this is, is said for styles alone, or by a name.
                true if only_styles || name.is_some() => found.style(t, prelude, registered),
                true => Tri::Unknown,
                false => found.test(t, horizontal),
            },
            functions: true,
        };
        reader.condition(rest, 0)
    })
}

/// Does `@supports` with this prelude apply?
pub fn evaluate_supports(prelude: &str, given: &Environment) -> Tri {
    let test = |t: &[Token]| {
        let (Some(first), Some(last)) = (t.first(), t.last()) else {
            return Tri::Unknown;
        };
        let text = tidy(&prelude[first.span.start..last.span.end]);
        // What was said last counts.
        match given.supports.iter().rfind(|s| s.0 == text) {
            Some((_, on)) => holds(*on),
            None if given.modern && is_test(t) => Tri::Yes,
            None => Tri::Unknown,
        }
    };
    let reader = Reader {
        test: &test,
        functions: true,
    };
    reader.condition(&significant(prelude), 0)
}

/// `display: grid` or `selector(…)`.
fn is_test(t: &[Token]) -> bool {
    match t {
        [
            Token {
                kind: Kind::Ident(_),
                ..
            },
            colon,
            _,
            ..,
        ] => colon.kind == Kind::Colon,
        [first, ..] => matches!(&first.kind, Kind::Function(f)
            if ["selector", "font-tech", "font-format"].contains(&f.to_ascii_lowercase().as_str())),
        [] => false,
    }
}

/// The same test may be written with other spaces.
fn tidy(test: &str) -> String {
    let mut out = normalize(test).to_ascii_lowercase();
    for (a, b) in [(" :", ":"), (": ", ":"), ("( ", "("), (" )", ")")] {
        out = out.replace(a, b);
    }
    out
}

/// One of the parts between commas is enough.
fn any(tokens: &[Token], part: impl Fn(&[Token]) -> Tri) -> Tri {
    let mut depth = 0;
    let mut from = 0;
    let mut result = Tri::No;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            Kind::Open(_) | Kind::Function(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            Kind::Comma if depth == 0 => {
                result = result.or(part(&tokens[from..i]));
                from = i + 1;
            }
            _ => {}
        }
    }
    result.or(part(&tokens[from..]))
}

fn holds(b: bool) -> Tri {
    if b { Tri::Yes } else { Tri::No }
}

fn significant(text: &str) -> Vec<Token> {
    let blank = |t: &Token| matches!(t.kind, Kind::Whitespace | Kind::Comment);
    lex(text).tokens.into_iter().filter(|t| !blank(t)).collect()
}

fn is_medium(name: &str) -> bool {
    name.eq_ignore_ascii_case("print") || name.eq_ignore_ascii_case("screen")
}

fn is(t: Option<&Token>, word: &str) -> bool {
    matches!(t, Some(t) if matches!(&t.kind, Kind::Ident(s) if s.eq_ignore_ascii_case(word)))
}

fn not(t: Tri) -> Tri {
    match t {
        Tri::Yes => Tri::No,
        Tri::No => Tri::Yes,
        Tri::Unknown => Tri::Unknown,
    }
}

/// One of the queries between commas.
fn query(t: &[Token], given: &Environment) -> Tri {
    let ident = |i: usize| match t.get(i).map(|t| &t.kind) {
        Some(Kind::Ident(s)) => Some(s.to_ascii_lowercase()),
        _ => None,
    };
    let reader = Reader {
        test: &|t| test(t, given),
        functions: false,
    };
    let negated = is(t.first(), "not") && ident(1).is_some();
    let start = usize::from(negated || is(t.first(), "only"));
    let Some(medium) = ident(start) else {
        return reader.condition(t, 0);
    };
    let medium = match medium.as_str() {
        "all" => Tri::Yes,
        m if is_medium(m) => match &given.medium {
            Some(g) if g == m => Tri::Yes,
            Some(_) => Tri::No,
            None => Tri::Unknown,
        },
        "not" if start == 0 => return reader.condition(t, 0),
        _ => return Tri::Unknown,
    };
    let rest = &t[start + 1..];
    let rest = match rest.first() {
        None => Tri::Yes,
        // `or` cannot follow a medium.
        Some(_) if is(rest.first(), "and") => match reader.joined(&rest[1..], 0) {
            Some((result, "and" | "")) => result,
            _ => return Tri::Unknown,
        },
        Some(_) => return Tri::Unknown,
    };
    let result = medium.and(rest);
    if negated { not(result) } else { result }
}

const MAX_DEPTH: usize = 16;

/// Reads `not`, `and`, `or` and parentheses, which all conditions share.
struct Reader<'a> {
    /// What is inside a pair of parentheses, or a whole function.
    test: &'a dyn Fn(&[Token]) -> Tri,
    /// `style(…)` and `selector(…)` can stand without parentheses.
    functions: bool,
}

impl Reader<'_> {
    fn condition(&self, t: &[Token], depth: usize) -> Tri {
        if is(t.first(), "not") {
            return match self.group(&t[1..], depth) {
                Some((result, end)) if end == t.len() - 1 => not(result),
                _ => Tri::Unknown,
            };
        }
        self.joined(t, depth).map_or(Tri::Unknown, |r| r.0)
    }

    /// `(a) and (b) and (c)`, or the same with `or`, and which it was.
    fn joined(&self, t: &[Token], depth: usize) -> Option<(Tri, &'static str)> {
        let (mut result, mut i) = self.group(t, depth)?;
        let word = ["and", "or"].into_iter().find(|w| is(t.get(i), w));
        while i < t.len() {
            if !is(t.get(i), word?) {
                return None;
            }
            let (next, len) = self.group(&t[i + 1..], depth)?;
            result = if word == Some("and") {
                result.and(next)
            } else {
                result.or(next)
            };
            i += 1 + len;
        }
        Some((result, word.unwrap_or("")))
    }

    /// Something in parentheses, and how many tokens it has.
    fn group(&self, t: &[Token], depth: usize) -> Option<(Tri, usize)> {
        let function = |t: Option<&Token>| {
            self.functions && matches!(t, Some(t) if matches!(t.kind, Kind::Function(_)))
        };
        let alone = function(t.first());
        if (t.first()?.kind != Kind::Open('(') && !alone) || depth > MAX_DEPTH {
            return None;
        }
        let mut open = 0;
        let close = t.iter().position(|t| {
            match t.kind {
                Kind::Open(_) | Kind::Function(_) => open += 1,
                Kind::Close(_) => open -= 1,
                _ => {}
            }
            open == 0
        })?;
        if alone {
            return Some(((self.test)(&t[..=close]), close + 1));
        }
        let inner = &t[1..close];
        let nested = matches!(inner.first(), Some(t) if t.kind == Kind::Open('('))
            || function(inner.first())
            || is(inner.first(), "not");
        let result = if nested {
            self.condition(inner, depth + 1)
        } else {
            (self.test)(inner)
        };
        Some((result, close + 1))
    }
}

/// A feature alone, or with a value after a colon.
fn named(t: &[Token]) -> Option<(String, Option<&Kind>)> {
    match t {
        [name] | [name, _, _] if t.len() == 1 || t[1].kind == Kind::Colon => match &name.kind {
            Kind::Ident(n) => Some((n.to_ascii_lowercase(), t.get(2).map(|t| &t.kind))),
            _ => None,
        },
        _ => None,
    }
}

/// `(width)`, `(min-width: 40em)`, `(400px <= width < 800px)`.
fn test(t: &[Token], given: &Environment) -> Tri {
    if let Some((name, value)) = named(t)
        && let Some((_, values, off)) = FEATURES.iter().find(|f| f.0 == name)
    {
        let Some(have) = given.feature(&name) else {
            return Tri::Unknown;
        };
        return match value {
            None => holds(have != *off),
            Some(Kind::Ident(v)) if values.contains(&v.to_ascii_lowercase().as_str()) => {
                holds(v.eq_ignore_ascii_case(have))
            }
            _ => Tri::Unknown,
        };
    }
    let size = |name: &str| match name {
        "width" => given.width,
        "height" => given.height,
        _ => None,
    };
    sized(t, size, pixels)
}

fn is_style(t: &Token) -> bool {
    matches!(&t.kind, Kind::Function(f) if f.eq_ignore_ascii_case("style"))
}

/// Does a query ask for something outside of `style(…)`?
fn sizes_too(t: &[Token]) -> bool {
    let mut open = 0;
    let mut inside = 0;
    for t in t {
        match &t.kind {
            _ if inside == 0 && is_style(t) => {
                open += 1;
                inside = open;
            }
            Kind::Function(_) if inside == 0 => return true,
            Kind::Open(_) | Kind::Function(_) => open += 1,
            Kind::Close(_) => {
                if inside == open {
                    inside = 0;
                }
                open -= 1;
            }
            Kind::Ident(w) if inside == 0 => {
                let word = |x: &str| w.eq_ignore_ascii_case(x);
                if !(word("and") || word("or") || word("not")) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// `--name` or `--name: value`, with the value as it is written.
fn custom(t: &[Token], src: &str) -> Option<(String, Option<String>)> {
    let Kind::Ident(name) = &t.first()?.kind else {
        return None;
    };
    if !name.starts_with("--") || name.len() < 3 {
        return None;
    }
    match t.get(1).map(|t| &t.kind) {
        None => Some((name.clone(), None)),
        Some(Kind::Colon) => {
            let end = t.last()?.span.end;
            let value = src.get(t[1].span.end..end)?.trim();
            Some((name.clone(), Some(value.to_string())))
        }
        _ => None,
    }
}

/// One word or number: every browser compares it as it is written.
fn plain(value: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || "-_.%#+".contains(c);
    !value.is_empty() && value.chars().all(word) && !wide(value)
}

/// Stands for some other value.
fn wide(value: &str) -> bool {
    let words = [
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
        "revert-rule",
    ];
    words.iter().any(|w| value.eq_ignore_ascii_case(w))
}

impl Container {
    /// `style(…)`, with everything in it.
    fn style(&self, t: &[Token], src: &str, registered: bool) -> Tri {
        let test = |t: &[Token]| {
            let Some((name, value)) = custom(t, src) else {
                return Tri::Unknown;
            };
            self.has(&name, value.as_deref(), registered)
        };
        let inner = &t[1..t.len().max(2) - 1];
        let nested = matches!(inner.first(), Some(t) if t.kind == Kind::Open('('))
            || is(inner.first(), "not");
        match nested {
            true => Reader {
                test: &test,
                functions: false,
            }
            .condition(inner, 1),
            false => test(inner),
        }
    }

    /// Does it have this value for a custom property, or any?
    fn has(&self, name: &str, value: Option<&str>, registered: bool) -> Tri {
        // Nothing to compare, or not with what is written.
        let odd = |v: &str| wide(v) || ["(", "!", "/*", "\\"].iter().any(|x| v.contains(x));
        // What a property is that was never set.
        if value.is_some_and(|v| v.eq_ignore_ascii_case("initial")) && !registered {
            return not(self.has(name, None, registered));
        }
        if value.is_some_and(odd) {
            return Tri::Unknown;
        }
        let mut result = Tri::Unknown;
        // What was said last counts.
        for (_, said, on) in self.styles.iter().filter(|s| s.0 == name) {
            let new = match (value, said.as_deref()) {
                (v, s) if v == s => holds(*on),
                (Some(_), None) if !on => Tri::No,
                (None, Some(s)) if *on && !odd(s) => Tri::Yes,
                (Some(v), Some(s)) if *on && !registered && plain(v) && plain(s) => Tri::No,
                _ => continue,
            };
            result = new;
        }
        result
    }

    fn test(&self, t: &[Token], horizontal: bool) -> Tri {
        // Everything in one test has to have one unit, and the size too.
        let mut units = t.iter().filter_map(|t| match &t.kind {
            k @ Kind::Dimension(..) => Some(measured(k).and_then(|m| m.1)),
            _ => None,
        });
        let unit = match units.next() {
            Some(None) => return Tri::Unknown,
            Some(u) if units.any(|v| v != u) => return Tri::Unknown,
            u => u.flatten(),
        };
        let size = |name: &str| {
            let same = match name {
                "width" => "inline-size",
                "height" => "block-size",
                "inline-size" => "width",
                "block-size" => "height",
                _ => return None,
            };
            let mut sizes = self.sizes.iter().rev();
            sizes
                .find(|s| {
                    (s.0 == name || (horizontal && s.0 == same)) && unit.is_none_or(|u| u == s.2)
                })
                .map(|s| s.1)
        };
        if let Some((name, value)) = named(t)
            && name == "orientation"
        {
            let (Some(w), Some(h), Some(Kind::Ident(v))) = (size("width"), size("height"), value)
            else {
                return Tri::Unknown;
            };
            return match v.to_ascii_lowercase().as_str() {
                "portrait" => holds(h >= w),
                "landscape" => holds(h < w),
                _ => Tri::Unknown,
            };
        }
        sized(t, size, |k| measured(k).map(|m| m.0))
    }
}

/// A test of a size, given what is known of sizes and how to read a length.
fn sized(
    t: &[Token],
    size: impl Fn(&str) -> Option<f64>,
    number: impl Fn(&Kind) -> Option<f64>,
) -> Tri {
    let Some((name, value)) = named(t) else {
        return range(t, size, number).map_or(Tri::Unknown, holds);
    };
    let (bound, name) = match name.split_once('-') {
        Some((b @ ("min" | "max"), n)) => (b, n),
        _ => ("", name.as_str()),
    };
    let Some(have) = size(name) else {
        return Tri::Unknown;
    };
    match (bound, value.map(number)) {
        ("", None) => holds(have != 0.0),
        ("min", Some(Some(n))) => holds(have >= n),
        ("max", Some(Some(n))) => holds(have <= n),
        ("", Some(Some(n))) => holds(have == n),
        _ => Tri::Unknown,
    }
}

/// `a < b`, or `a < b < c` with the feature in the middle.
fn range(
    t: &[Token],
    size: impl Fn(&str) -> Option<f64>,
    number: impl Fn(&Kind) -> Option<f64>,
) -> Option<bool> {
    let number = |t: &Token| match &t.kind {
        Kind::Ident(name) => size(&name.to_ascii_lowercase()),
        k => number(k),
    };
    let is_name = |t: &Token| matches!(t.kind, Kind::Ident(_));
    // An operator, whose two characters must touch, and what follows it.
    let operator = |t: &[Token]| -> Option<(char, bool, usize)> {
        let Kind::Delim(c @ ('<' | '>' | '=')) = t.first()?.kind else {
            return None;
        };
        let equal = matches!(t.get(1), Some(n) if n.kind == Kind::Delim('='));
        if !equal {
            return Some((c, c == '=', 1));
        }
        (c != '=' && t[0].span.end == t[1].span.start).then_some((c, true, 2))
    };
    let holds = |a: f64, op: (char, bool, usize), b: f64| match op {
        ('<', equal, _) => a < b || (equal && a == b),
        ('>', equal, _) => a > b || (equal && a == b),
        _ => a == b,
    };
    let first = t.first()?;
    let op = operator(&t[1..])?;
    let second = t.get(1 + op.2)?;
    if is_name(first) == is_name(second) {
        return None;
    }
    let left = holds(number(first)?, op, number(second)?);
    let rest = &t[2 + op.2..];
    if rest.is_empty() {
        return Some(left);
    }
    let next = operator(rest)?;
    let third = rest.get(next.2)?;
    // Both have to point the same way.
    let fine = is_name(second)
        && !is_name(third)
        && next.0 == op.0
        && op.0 != '='
        && rest.len() == next.2 + 1;
    let right = holds(number(second)?, next, number(third)?);
    fine.then_some(left && right)
}

/// A font size set in the browser changes `em` and `rem`; 16 pixels is what
/// they have without.
fn pixels(k: &Kind) -> Option<f64> {
    measured(k).map(|(n, unit)| {
        if matches!(unit, Some("em" | "rem")) {
            n * 16.0
        } else {
            n
        }
    })
}

/// A length in `px`, `em` or `rem`, and which; zero may have none.
fn measured(k: &Kind) -> Option<(f64, Option<&'static str>)> {
    match k {
        Kind::Number(n) if *n == 0.0 => Some((0.0, None)),
        Kind::Dimension(n, unit) => match unit.to_ascii_lowercase().as_str() {
            "px" => Some((*n, Some("px"))),
            "in" => Some((n * 96.0, Some("px"))),
            "em" => Some((*n, Some("em"))),
            "rem" => Some((*n, Some("rem"))),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_cascade::condition::compatible;

    fn c(a: &str, b: &str) -> Tri {
        compatible(
            &[parse_condition("media", a)],
            &[parse_condition("media", b)],
        )
    }

    #[test]
    fn media() {
        assert_eq!(c("(min-width: 600px)", "(width < 600px)"), Tri::No);
        assert_eq!(c("(min-width: 600px)", "(max-width: 600px)"), Tri::Yes);
        assert_eq!(c("(min-width: 40em)", "(max-width: 600px)"), Tri::Unknown);
        assert_eq!(
            c(
                "(prefers-color-scheme: dark)",
                "(prefers-color-scheme:light)"
            ),
            Tri::No
        );
        assert_eq!(c("screen and (min-width: 1px)", "print"), Tri::No);
        assert_eq!(c("not print", "print"), Tri::Unknown);
        assert_eq!(c("print, screen", "print"), Tri::Unknown);
    }

    #[test]
    fn evaluation() {
        let mut given = Environment::default();
        for x in [
            "width: 800px",
            "Prefers-Color-Scheme: dark",
            "screen",
            "hover:none",
            "prefers-reduced-motion: reduce",
        ] {
            given.add(x).unwrap();
        }
        use Tri::{No, Unknown, Yes};
        for (query, want) in [
            ("", Yes),
            ("all", Yes),
            ("not all", No),
            ("screen", Yes),
            ("PRINT", No),
            ("not print", Yes),
            ("not screen and (width: 1px)", Yes),
            (
                "only screen and (min-width: 50em) and (max-width: 800px)",
                Yes,
            ),
            ("(min-width: 801px)", No),
            ("(width < 0)", No),
            ("(min-width: 0)", Yes),
            ("(400px <= width < 800px)", No),
            ("(400px < width <= 50rem)", Yes),
            ("(900px > width)", Yes),
            ("(width = 800px)", Yes),
            ("(width)", Yes),
            ("print, (width > 1px)", Yes),
            ("print, (width < 1px)", No),
            ("not (width < 1px)", Yes),
            ("((width < 1px) or (not (width < 2px)))", Yes),
            ("(prefers-color-scheme: dark)", Yes),
            ("(prefers-color-scheme: LIGHT)", No),
            ("(prefers-color-scheme)", Yes),
            ("(hover)", No),
            ("(prefers-reduced-motion)", Yes),
            // One side is enough, whatever the other is.
            ("(height > 1px) and (width < 1px)", No),
            ("(height > 1px), (width > 1px)", Yes),
            // Not given, or not known.
            ("(height > 1px)", Unknown),
            ("(orientation: portrait)", Unknown),
            ("(pointer: fine)", Unknown),
            ("(prefers-color-scheme: drak)", Unknown),
            ("not (prefers-color-scheme: drak)", Unknown),
            ("(prefers-reduced-transparency: reduce)", Unknown),
            ("(min-aspect-ratio: 1/1)", Unknown),
            ("(width > calc(1px + 1px))", Unknown),
            ("(width > 1vw)", Unknown),
            ("tty", Unknown),
            // Not valid, which browsers read as false.
            ("screen or (width > 1px)", Unknown),
            ("(width > 1px) and (width > 1px) or (width > 1px)", Unknown),
            ("(1px < width > 2px)", Unknown),
            ("(width > 1px > 0)", Unknown),
            ("(1px < 2px)", Unknown),
            ("(width < = 900px)", Unknown),
            ("(width > 1px) (width > 1px)", Unknown),
            ("not", Unknown),
            ("and", Unknown),
            (",", Unknown),
            ("(", Unknown),
        ] {
            assert_eq!(evaluate(query, &given), want, "{query}");
        }
        assert_eq!(evaluate("screen", &Environment::default()), Unknown);
        given.add("height: 900px").unwrap();
        assert_eq!(evaluate("(orientation: portrait)", &given), Yes);
        evaluate(&"(".repeat(5000), &given);
        evaluate(&"not (".repeat(5000), &given);

        for bad in ["wdith: 1px", "width: 1vw", "hover: yes", "tty", "", "width"] {
            assert!(Environment::default().add(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn containers() {
        use Tri::{No, Unknown, Yes};
        let mut given = Environment::default();
        assert_eq!(
            evaluate_container("(width > 1px)", &given, true, false),
            Unknown
        );
        for x in [
            "width: 400px",
            "width: 20em",
            "card inline-size: 300px",
            "Side",
            "card height: 100px",
        ] {
            given.add_container(x).unwrap();
        }
        for (query, want) in [
            ("(width > 300px)", Yes),
            ("(min-width: 401px)", No),
            ("not (min-width: 401px)", Yes),
            ("(inline-size = 400px)", Yes),
            ("(width >= 20em)", Yes),
            ("(100px < width < 5in)", Yes),
            ("(width > 0)", Yes),
            ("card (width < 400px) and (orientation: landscape)", Yes),
            ("card (width > 300px), (width > 300px)", Yes),
            ("card", Yes),
            ("Side", Yes),
            ("(width > 300px) or style(--x: y)", Yes),
            ("(width < 300px) and scroll-state(stuck: top)", No),
            // Not given, or in another unit, or another name.
            ("(width > 20rem)", Unknown),
            ("(1em < width < 900px)", Unknown),
            ("(height > 1px)", Unknown),
            ("CARD (width > 1px)", Unknown),
            ("Side (width > 1px)", Unknown),
            ("style(--x: y)", Unknown),
            ("(aspect-ratio > 1)", Unknown),
            ("", Unknown),
            ("not", Unknown),
        ] {
            assert_eq!(
                evaluate_container(query, &given, true, false),
                want,
                "{query}"
            );
        }
        assert_eq!(
            evaluate_container("(inline-size > 1px)", &given, false, false),
            Unknown
        );
        given.add_container("none").unwrap();
        assert_eq!(
            evaluate_container("not (width > 1px)", &given, true, false),
            No
        );
        for bad in [
            "",
            "size: 1px",
            "width: 1vw",
            "width: -1px",
            "a b c: 1px",
            "1px",
        ] {
            assert!(given.add_container(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn supports() {
        use Tri::{No, Unknown, Yes};
        let mut given = Environment::default();
        for x in ["display:grid", "(gap : 1px)", "not selector(:has( a ))"] {
            given.add_supports(x).unwrap();
        }
        let ask = |q: &str, given: &Environment| evaluate_supports(q, given);
        for (query, want) in [
            ("(display: grid)", Yes),
            ("( Display : GRID )", Yes),
            ("not (display: grid)", No),
            ("(display: grid) and (gap: 1px)", Yes),
            ("selector(:has(a))", No),
            ("(not (selector(:has(a))))", Yes),
            ("(display: grid) or (display: nope)", Yes),
            ("(display: nope)", Unknown),
            ("display: grid", Unknown),
            ("", Unknown),
        ] {
            assert_eq!(ask(query, &given), want, "{query}");
        }
        given.add_supports("all").unwrap();
        assert_eq!(ask("(display: nope) and selector(a)", &given), Yes);
        assert_eq!(ask("selector(:has(a))", &given), No);
        assert_eq!(ask("(nope)", &given), Unknown);
        assert_eq!(ask("nope(a)", &given), Unknown);
        for bad in ["", "not", "grid", "nope(a)"] {
            assert!(given.add_supports(bad).is_err(), "{bad}");
        }
        ask(&"(".repeat(5000), &given);
        ask(&"selector(".repeat(5000), &given);
    }

    #[test]
    fn styles_of_containers() {
        use Tri::{No, Unknown, Yes};
        let ask = |given: &[&str], query: &str| {
            let mut e = Environment::default();
            for g in given {
                e.add_container(g).unwrap_or_else(|m| panic!("{g}: {m}"));
            }
            evaluate_container(query, &e, true, false)
        };
        for (given, query, want) in [
            ("style(--x: a)", "style(--x:a)", Yes),
            ("style(--x: a)", "style(--x: A)", No),
            ("style(--x: a)", "not style(--x: a)", No),
            ("style(--x: a)", "style(--x)", Yes),
            ("style(--x: a)", "style(--X)", Unknown),
            ("style(--x: a)", "style((--x: a) or (--y))", Yes),
            ("style(--x: a)", "style(not (--x: a))", No),
            ("style(--x: a)", "card style(--x: a)", Unknown),
            (
                "card style(--x: a)",
                "card style(--x: a) and (width > 1px)",
                Unknown,
            ),
            (
                "card style(--x: b)",
                "card style(--x: a) and (width > 1px)",
                No,
            ),
            // The size can belong to another element than the style.
            ("style(--x: a)", "style(--x: a) and (width > 1px)", Unknown),
            // Browsers differ on quotation marks, and `var()` can be anything.
            ("style(--x: 'a')", "style(--x: \"a\")", Unknown),
            ("style(--x: a)", "style(--x: var(--y))", Unknown),
            ("style(--x: a)", "style(--x: initial)", No),
            ("not style(--x)", "style(--x: initial)", Yes),
            ("not style(--x)", "style(--x: a)", No),
            ("not style(--x: a)", "style(--x: a)", No),
            ("not style(--x: a)", "style(--x: b)", Unknown),
            ("not card style(--x)", "card style(--x)", No),
            ("style(--x)", "style(--x)", Yes),
            ("style(--x)", "style(--x: a)", Unknown),
            ("style(--x: a)", "style(color: red)", Unknown),
            // Every element has styles, whether it is a container or not.
            ("none", "style(--x)", Unknown),
            ("none", "card style(--x)", No),
        ] {
            assert_eq!(ask(&[given], query), want, "{given} | {query}");
        }
        assert_eq!(ask(&["none", "style(--x: a)"], "style(--x: a)"), Yes);
        assert_eq!(
            ask(&["style(--x: a)", "style(--x: b)"], "style(--x: b)"),
            Yes
        );
        // With `@property`, `1.0px` can be `1px`.
        let mut e = Environment::default();
        e.add_container("style(--x: 1px)").unwrap();
        assert_eq!(
            evaluate_container("style(--x: 1.0px)", &e, true, true),
            Unknown
        );
        assert_eq!(evaluate_container("style(--x: 1px)", &e, true, true), Yes);
        for bad in [
            "style()",
            "style(color: red)",
            "style(--x) or style(--y)",
            "a b style(--x)",
            "style(--)",
        ] {
            assert!(e.add_container(bad).is_err(), "{bad}");
        }
    }
}
