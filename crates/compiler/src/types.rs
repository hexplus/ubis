//! Types of tokens: declared with `@tokens color { ... }`, or evident from the
//! value. A custom property itself has none, so a wrong one goes unnoticed
//! until the declaration that uses it is silently dropped.

use crate::model::*;
use std::collections::{HashMap, HashSet};
use ubis_analysis::{Diagnostic, Severity, Source};
use ubis_syntax::{Kind, Token as Tok, lex};

/// What a token can be declared as.
pub const KINDS: [&str; 7] = [
    "color",
    "length",
    "percentage",
    "number",
    "time",
    "angle",
    "flex",
];

/// Coarse type of a value, only where the syntax alone settles it.
pub fn value_kind(value: &str) -> &'static str {
    let toks: Vec<_> = lex(value)
        .tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    match &toks[..] {
        [t] => match &t.kind {
            Kind::Hash(..) => "color",
            Kind::Number(n) if *n == 0.0 => "other", // also a length
            Kind::Number(_) => "number",
            Kind::Percentage => "percentage",
            Kind::Dimension(_, u) => match u.to_ascii_lowercase().as_str() {
                "s" | "ms" => "time",
                "deg" | "rad" | "grad" | "turn" => "angle",
                "fr" => "flex",
                _ => "length",
            },
            _ => "other",
        },
        [f, .., _] => match &f.kind {
            Kind::Function(n)
                if matches!(
                    n.to_ascii_lowercase().as_str(),
                    "rgb"
                        | "rgba"
                        | "hsl"
                        | "hsla"
                        | "hwb"
                        | "lab"
                        | "lch"
                        | "oklab"
                        | "oklch"
                        | "color"
                        | "color-mix"
                ) && first_close(&toks) == Some(toks.len() - 1) =>
            {
                "color"
            }
            _ => "other",
        },
        [] => "other",
    }
}

/// Index of the bracket that closes the first token.
fn first_close(toks: &[ubis_syntax::Token]) -> Option<usize> {
    let mut depth = 0;
    toks.iter().position(|t| {
        match t.kind {
            Kind::Function(_) | Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        depth == 0
    })
}

/// Custom properties that `var()` puts directly into a value rather than into
/// another function, and whether that is the whole value.
pub fn top_vars(tokens: &[Tok]) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let (mut depth, mut parts) = (0, 0);
    let solid = |t: &&Tok| !matches!(t.kind, Kind::Whitespace | Kind::Comment);
    let toks: Vec<&Tok> = tokens.iter().filter(solid).collect();
    for (i, t) in toks.iter().enumerate() {
        if depth == 0 {
            parts += 1;
            if let (Kind::Function(f), Some(Kind::Ident(n))) =
                (&t.kind, toks.get(i + 1).map(|t| &t.kind))
                && f.eq_ignore_ascii_case("var")
            {
                out.push(n.clone());
            }
        }
        match t.kind {
            Kind::Function(_) | Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
    }
    let alone = out.len() == 1 && parts == 1;
    (out, alone)
}

/// The type of every token: declared, evident, or that of the token it
/// stands for. "other" when that does not settle it.
pub fn kinds(tokens: &[Token], sources: &[Source]) -> HashMap<String, &'static str> {
    let index: HashMap<&str, &Token> = tokens.iter().rev().map(|t| (t.name.as_str(), t)).collect();
    let mut out = HashMap::new();
    for t in tokens {
        // Aliases of aliases; as many steps as there are tokens is a cycle.
        let mut at = t;
        let mut kind = "other";
        for _ in 0..tokens.len() {
            let text = at.value.span.of(&sources[at.value.source].text);
            kind = at.kind.unwrap_or_else(|| value_kind(text));
            if kind != "other" {
                break;
            }
            let next = match top_vars(&lex(text).tokens) {
                (v, true) => index.get(v[0].as_str()),
                _ => None,
            };
            match next {
                Some(n) => at = n,
                None => break,
            }
        }
        out.entry(t.name.clone()).or_insert(kind);
    }
    out
}

pub fn check(model: &Model, sources: &[Source], out: &mut Vec<Diagnostic>) {
    let kinds = kinds(&model.tokens, sources);
    let mut declared: HashMap<&str, &Token> = HashMap::new();
    for t in model.tokens.iter().filter(|t| t.kind.is_some()) {
        declared.entry(&t.name).or_insert(t);
    }
    let themed = model
        .themes
        .iter()
        .flat_map(|t| t.tokens.iter().map(move |x| (x, Some(t))));
    for (t, theme) in model.tokens.iter().map(|t| (t, None)).chain(themed) {
        let Some(owner) = declared.get(t.name.as_str()) else {
            continue;
        };
        let want = owner.kind.unwrap_or("other");
        let Some(is) = misfit(want, t.value.span.of(&sources[t.value.source].text), &kinds) else {
            continue;
        };
        let place = theme.map_or(String::new(), |t| format!(" in theme `{}`", t.name));
        let mut d = Diagnostic::new(
            "UB1207",
            Severity::Error,
            format!(
                "`{}` is declared as a {want}, but{place} it is {is}",
                t.name
            ),
            t.at.source,
            t.at.span,
        );
        if theme.is_some() {
            d = d.label(owner.at.source, owner.at.span, "declared here");
        }
        out.push(d);
    }

    // Plain CSS and recipes may set a token to anything for part of a page.
    let local: HashSet<&str> = model.local_vars.iter().map(String::as_str).collect();
    for u in &model.uses {
        for v in u.vars.iter().filter(|v| !local.contains(v.as_str())) {
            let Some(&kind) = kinds.get(v).filter(|k| **k != "other") else {
                continue;
            };
            let wrong = if kind == "color" {
                takes_numbers(&u.property)
            } else {
                u.alone && takes_color(&u.property)
            };
            if wrong {
                out.push(
                    Diagnostic::new(
                        "UB1208",
                        Severity::Warning,
                        format!("`{v}` is a {kind}, which `{}` does not take", u.property),
                        u.at.source,
                        u.at.span,
                    )
                    .note(
                        "browsers ignore this declaration, without falling back to an earlier one",
                    ),
                );
            }
        }
    }
}

/// What a value is instead of `want`, if that is certain.
fn misfit(want: &str, value: &str, kinds: &HashMap<String, &'static str>) -> Option<String> {
    let lexed = lex(value).tokens;
    let toks: Vec<&Tok> = lexed
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let a = |kind: &str| {
        if kind.starts_with('a') {
            format!("an {kind}")
        } else {
            format!("a {kind}")
        }
    };
    match value_kind(value) {
        "other" => {}
        k if k == want => return None,
        k => return Some(a(k)),
    }
    if let (v, true) = top_vars(&lexed) {
        let k = *kinds.get(&v[0])?;
        return (k != "other" && k != want).then(|| format!("`{}`, {}", v[0], a(k)));
    }
    let mut depth = 0;
    let mut parts = 0;
    for t in &toks {
        let closes = matches!(t.kind, Kind::Close(_));
        parts += usize::from(depth == 0);
        match t.kind {
            Kind::Function(_) | Kind::Open(_) => depth += 1,
            _ if closes => depth -= 1,
            _ => {}
        }
    }
    if parts != 1 {
        return Some(if parts == 0 {
            "empty".into()
        } else {
            "several values".into()
        });
    }
    match &toks[0].kind {
        Kind::Ident(n) => {
            let n = n.to_ascii_lowercase();
            let wide = ["initial", "inherit", "unset", "revert", "revert-layer"];
            let fits = wide.contains(&n.as_str())
                || (want == "color" && COLORS.split_ascii_whitespace().any(|c| c == n));
            (!fits).then(|| format!("`{n}`"))
        }
        Kind::String(_) => Some("a string".into()),
        Kind::Url(_) => Some("a URL".into()),
        _ => None, // `calc()`, `var()` with a fallback, zero
    }
}

/// Properties whose value is always a color.
fn takes_color(p: &str) -> bool {
    p == "color" || p == "fill" || p.ends_with("-color")
}

/// Properties of which no part can be a color.
fn takes_numbers(p: &str) -> bool {
    let starts = [
        "padding",
        "margin",
        "inset",
        "min-",
        "max-",
        "font-size",
        "flex",
    ];
    let ends = [
        "-width",
        "-radius",
        "-duration",
        "-delay",
        "-offset",
        "-spacing",
        "gap",
    ];
    let names = [
        "width",
        "height",
        "block-size",
        "inline-size",
        "top",
        "right",
        "bottom",
        "left",
        "line-height",
        "font-weight",
        "opacity",
        "z-index",
        "order",
    ];
    names.contains(&p)
        || starts.iter().any(|s| p.starts_with(s))
        || ends.iter().any(|e| p.ends_with(e))
}

/// Every keyword that is a color, lower-cased.
const COLORS: &str = "transparent currentcolor \
    aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet \
    brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan \
    darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta \
    darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue \
    darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey \
    dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray \
    green greenyellow grey honeydew hotpink indianred indigo ivory khaki lavender lavenderblush \
    lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray \
    lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray \
    lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon \
    mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue \
    mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin \
    navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen \
    paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple \
    rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna \
    silver skyblue slateblue slategray slategrey snow springgreen steelblue tan teal thistle \
    tomato turquoise violet wheat white whitesmoke yellow yellowgreen \
    accentcolor accentcolortext activetext buttonborder buttonface buttontext canvas canvastext \
    field fieldtext graytext highlight highlighttext linktext mark marktext selecteditem \
    selecteditemtext visitedtext";
