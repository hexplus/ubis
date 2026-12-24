//! At-rules that browsers ignore, or read only in part: keyframes, `@property`,
//! and those in a place where they cannot be.

use crate::validity::Problem;
use crate::validity_data::WIDE;
use ubis_syntax::{AtRule, Declaration, Item, Kind, Span, Token, lex};

/// Browsers skip these inside of a style rule.
const OUTSIDE: [&str; 12] = [
    "keyframes",
    "-webkit-keyframes",
    "font-face",
    "property",
    "page",
    "counter-style",
    "font-feature-values",
    "font-palette-values",
    "import",
    "namespace",
    "charset",
    "position-try",
];

/// What `syntax` in `@property` can name.
const SYNTAXES: [&str; 15] = [
    "angle",
    "color",
    "custom-ident",
    "image",
    "integer",
    "length",
    "length-percentage",
    "number",
    "percentage",
    "resolution",
    "string",
    "time",
    "transform-function",
    "transform-list",
    "url",
];

fn problem(code: &'static str, message: String, span: Span, help: &str) -> Problem {
    Problem {
        code,
        message,
        certain: true,
        span: Some(span),
        typo: None,
        help: (!help.is_empty()).then(|| help.into()),
        planned: false,
        note: None,
        edit: None,
    }
}

/// `styled` says whether it is in a style rule.
pub fn check(r: &AtRule, styled: bool, src: &str) -> Vec<Problem> {
    let mut out = Vec::new();
    let statement = r.name == "layer" && r.body.is_none();
    if styled && (OUTSIDE.contains(&r.name.as_str()) || statement) {
        let m = format!("browsers ignore `@{}` inside of a style rule", r.name);
        let help = "move it out of the rule";
        out.push(problem("UB0013", m, r.name_span, help));
        return out;
    }
    let solid = |t: &Token| !matches!(t.kind, Kind::Whitespace | Kind::Comment);
    let tokens: Vec<Token> = lex(r.prelude.of(src))
        .tokens
        .into_iter()
        .filter(solid)
        .collect();
    // Another tool fills this in.
    let filled = |t: &Token| matches!(t.kind, Kind::Delim('$' | '#' | '%') | Kind::Open('{'));
    if tokens.iter().any(filled) {
        return out;
    }
    let shown = r.prelude.of(src).trim();
    let wide = |w: &str| WIDE.contains(&w);
    // The whole rule, up to its block.
    let place = Span::new(r.name_span.start, r.prelude.end.max(r.name_span.end));
    match r.name.as_str() {
        "keyframes" | "-webkit-keyframes" => {
            let fine = match &tokens[..] {
                [t] => match &t.kind {
                    Kind::Ident(n) => {
                        let n = n.to_ascii_lowercase();
                        !wide(&n) && !matches!(n.as_str(), "none" | "default")
                    }
                    Kind::String(_) => true,
                    _ => false,
                },
                // `@keyframes :global(name)` is for CSS Modules.
                [t, ..] => t.kind == Kind::Colon,
                [] => false,
            };
            if !fine {
                let m = if shown.is_empty() {
                    "these keyframes have no name, so browsers skip them".to_string()
                } else {
                    format!("`{shown}` cannot be the name of keyframes, so browsers skip them")
                };
                out.push(problem("UB0013", m, place, ""));
            }
        }
        "layer" => {
            let names: Vec<&[Token]> = tokens.split(|t| t.kind == Kind::Comma).collect();
            let name = |n: &&[Token]| {
                n.iter().enumerate().all(|(i, t)| {
                    let touches = i == 0 || n[i - 1].span.end == t.span.start;
                    let kind = if i % 2 == 0 {
                        matches!(t.kind, Kind::Ident(_))
                    } else {
                        t.kind == Kind::Delim('.')
                    };
                    touches && kind
                }) && n.len() % 2 == 1
            };
            let m = if tokens.is_empty() {
                r.body
                    .is_none()
                    .then(|| "browsers skip this `@layer`, which names nothing".to_string())
            } else if !names.iter().all(name) {
                Some(format!(
                    "`{shown}` cannot be the name of a layer, so browsers skip this"
                ))
            } else if r.body.is_some() && names.len() > 1 {
                Some("a layer with a block has one name, so browsers skip this one".to_string())
            } else {
                None
            };
            out.extend(m.map(|m| problem("UB0013", m, place, "")));
        }
        "property" => out.extend(property(r, &tokens, shown, place, src)),
        _ => {}
    }
    out
}

/// Browsers need all of it to be right, or skip the rule.
fn property(r: &AtRule, prelude: &[Token], shown: &str, place: Span, src: &str) -> Option<Problem> {
    let bad = |m: String, span: Span, help: &str| Some(problem("UB0014", m, span, help));
    let named = matches!(prelude, [t] if matches!(&t.kind, Kind::Ident(n) if n.starts_with("--")));
    if !named {
        let m = format!("`@property {shown}` does not name a custom property");
        return bad(m, place, "write `@property --name`");
    }
    r.body?;
    let get = |name: &str| {
        r.items.iter().rev().find_map(|i| match i {
            Item::Declaration(d) if d.name == name => Some(d),
            _ => None,
        })
    };
    let skipped = "so browsers skip `@property";
    let Some(syntax) = get("syntax") else {
        let m = format!("`syntax` is missing, {skipped} {shown}`");
        return bad(m, place, "write `syntax: \"*\"` to allow every value");
    };
    let value = syntax.value.of(src);
    let tokens = lex(value).tokens;
    let [
        Token {
            kind: Kind::String(text),
            ..
        },
    ] = &tokens[..]
    else {
        let m = format!("`syntax` has to be a string, {skipped} {shown}`");
        return bad(m, syntax.value, "write quotes around it");
    };
    let Some(inherits) = get("inherits") else {
        let m = format!("`inherits` is missing, {skipped} {shown}`");
        return bad(m, place, "write `inherits: true`, as without `@property`");
    };
    let word = inherits.value.of(src).to_ascii_lowercase();
    if !matches!(word.as_str(), "true" | "false") {
        let m = format!("`inherits` is `true` or `false`, {skipped} {shown}`");
        return bad(m, inherits.value, "");
    }
    if text.trim() == "*" {
        return None;
    }
    if text.trim().is_empty() {
        let m = format!("`syntax` is empty, {skipped} {shown}`");
        return bad(
            m,
            syntax.value,
            "write `syntax: \"*\"` to allow every value",
        );
    }
    for part in text.split('|').map(str::trim) {
        let part = part.trim_end_matches(['+', '#']);
        let name = part.strip_prefix('<').and_then(|p| p.strip_suffix('>'));
        if let Some(name) = name
            && !SYNTAXES.contains(&name)
        {
            return Some(Problem {
                certain: false,
                typo: Some((name.to_string(), SYNTAXES.to_vec())),
                ..problem(
                    "UB0014",
                    format!("`<{name}>` is not a type of value, {skipped} {shown}`"),
                    syntax.value,
                    "",
                )
            });
        }
    }
    if get("initial-value").is_none() {
        let m = format!("`initial-value` is missing, {skipped} {shown}`");
        let help = "only `syntax: \"*\"` can do without it";
        return bad(m, place, help);
    }
    None
}

/// `from`, `to` or percentages, in what is between the braces of `@keyframes`.
pub fn keyframe(prelude: Span, src: &str) -> Option<Problem> {
    let text = prelude.of(src);
    let tokens: Vec<Token> = lex(text)
        .tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    if tokens
        .iter()
        // WebKit takes `calc(10%)`.
        .any(|t| {
            matches!(
                t.kind,
                Kind::Delim('$' | '#' | '%') | Kind::Open(_) | Kind::Function(_)
            )
        })
    {
        return None;
    }
    for part in tokens.split(|t| t.kind == Kind::Comma) {
        let percentage = |t: &Token| {
            let number = t.span.of(text).trim_end_matches('%').parse::<f64>();
            number.map_or(true, |n| (0.0..=100.0).contains(&n))
        };
        let (m, help) = match part {
            [t] => match &t.kind {
                Kind::Percentage if percentage(t) => continue,
                Kind::Percentage => (
                    format!("`{}` is not between 0% and 100%", t.span.of(text)),
                    String::new(),
                ),
                Kind::Ident(w) if matches!(w.to_ascii_lowercase().as_str(), "from" | "to") => {
                    continue;
                }
                Kind::Number(_) => {
                    let n = t.span.of(text);
                    let m = format!("`{n}` is not a percentage, so browsers skip this keyframe");
                    let start = prelude.start + t.span.start;
                    let edit = percentage(t).then(|| {
                        let place = Span::new(start, start + n.len());
                        (place, format!("{n}%"))
                    });
                    return Some(Problem {
                        edit,
                        ..problem("UB0012", m, prelude, &format!("write `{n}%`"))
                    });
                }
                _ => (
                    format!("`{}` does not say when in the animation", t.span.of(text)),
                    "write `from`, `to` or a percentage".to_string(),
                ),
            },
            // `entry 10%`, for animations that follow scrolling.
            [name, t] if matches!(name.kind, Kind::Ident(_)) && t.kind == Kind::Percentage => {
                continue;
            }
            _ => (
                format!("`{}` does not say when in the animation", text.trim()),
                "write `from`, `to` or a percentage".to_string(),
            ),
        };
        let m = format!("{m}, so browsers skip this keyframe");
        return Some(problem("UB0012", m, prelude, &help));
    }
    None
}

/// `!important` among keyframes.
pub fn important(d: &Declaration, src: &str) -> Problem {
    let m = format!(
        "browsers skip `{}` here, because `!important` cannot be in keyframes",
        d.name
    );
    let rest = &src[d.value.end..d.span.end];
    let end = d.value.end + rest.trim_end_matches(';').len();
    Problem {
        edit: Some((Span::new(d.value.end, end), String::new())),
        ..problem("UB0012", m, d.span, "remove `!important`")
    }
}
