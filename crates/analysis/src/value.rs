//! What a property comes to: the winner's value with its custom properties in
//! place, or that of an element around it if it is inherited.

use crate::explain::{Answer, Element, Explanation, explain_settled};
use crate::inherit_data::{INHERITED, OWN, UNSURE};
use crate::ir::Ir;
use crate::matching::settle;
use crate::page::Page;
use crate::states::foreign;
use crate::support::everywhere_value;
use crate::validity::{accepted, is_property, surely};
use serde_json::{Value, json};
use std::collections::HashMap;
use ubis_cascade::Tri;
use ubis_syntax::{Kind, lex};

/// Custom properties can double a value again and again.
const MAX_LENGTH: usize = 10_000;
/// How many of them can be inside of each other.
const MAX_DEPTH: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// As written, with custom properties in place.
    Set(String),
    /// The same, if browsers take the value. Otherwise the declaration counts
    /// as `unset`.
    Unchecked(String),
    /// Nothing sets it, here or where it could be inherited from. What browsers
    /// have for the element at this position counts: the one asked about, or one
    /// around it that it inherits from.
    Default(usize),
    /// The initial value of the property, whatever the element is.
    Initial,
    /// Why that cannot be said.
    Open(String),
}

/// A declaration, and the element that it is for: a position in the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct From {
    pub element: usize,
    pub decl: usize,
}

#[derive(Clone, Debug)]
pub struct Traced {
    pub outcome: Outcome,
    pub from: Option<From>,
    /// Custom properties in the order in which they are needed.
    pub variables: Vec<(String, Outcome, Option<From>)>,
    subject: usize,
}

pub fn trace(ir: &Ir, page: &Page, property: &str) -> Traced {
    let mut page = page.clone();
    settle(&mut page);
    let subject = page.subject;
    let mut t = Tracer {
        ir,
        page,
        left: 20_000_000 / ir.decls.len().max(1000),
        known: HashMap::new(),
        variables: Vec::new(),
        depth: 0,
    };
    let (outcome, from) = t.value(subject, property);
    Traced {
        outcome,
        from,
        variables: t.variables,
        subject,
    }
}

type Found = (Outcome, Option<From>);

fn open(why: impl Into<String>) -> Found {
    (Outcome::Open(why.into()), None)
}

struct Tracer<'a> {
    ir: &'a Ir,
    page: Page,
    /// How often all declarations can still be looked at.
    left: usize,
    /// `None` while it is worked out.
    known: HashMap<(usize, String), Option<Found>>,
    variables: Vec<(String, Outcome, Option<From>)>,
    depth: usize,
}

impl Tracer<'_> {
    fn ask(&mut self, element: usize, property: &str) -> Option<Explanation> {
        self.left = self.left.checked_sub(1)?;
        self.page.subject = element;
        self.page.nodes[element].element.closed = true;
        Some(explain_settled(self.ir, &self.page, property))
    }

    fn value(&mut self, mut element: usize, property: &str) -> Found {
        // From the inside out, as long as it is inherited.
        let mut start = element;
        loop {
            let Some(e) = self.ask(element, property) else {
                return open("this page is too large to follow it");
            };
            // Is that because nothing sets it here?
            let untouched = match (e.answer(), e.default_winner) {
                (Answer::Wins, Some(w)) => {
                    let from = From {
                        element,
                        decl: e.candidates[w].decl,
                    };
                    match self.winner(from, property) {
                        Ok(found) => return found,
                        Err(up) => up,
                    }
                }
                (Answer::Unset, _) => match self.untouched(element, property) {
                    Ok(found) => return found,
                    Err(up) => up,
                },
                _ => {
                    let e = name(&self.page.nodes[element].element);
                    return open(format!(
                        "which declaration of `{property}` counts for `{e}` is open"
                    ));
                }
            };
            match self.page.nodes[element].parent {
                Some(p) => {
                    element = p;
                    if !untouched {
                        start = p;
                    }
                }
                None if self.page.whole() && untouched => return (Outcome::Default(start), None),
                None if self.page.whole() => return (Outcome::Initial, None),
                None => {
                    let e = name(&self.page.nodes[element].element);
                    return open(format!(
                        "it is inherited, and what is around `{e}` is not known"
                    ));
                }
            }
        }
    }

    /// `Err(false)` if the parent decides.
    fn winner(&mut self, from: From, property: &str) -> Result<Found, bool> {
        let d = &self.ir.decls[from.decl];
        let mut text = d.value.clone();
        if !d.vars.is_empty() {
            text = match self.substitute(&text, from.element) {
                Err(why) => return Ok(open(why)),
                Ok(Some(t)) if property.starts_with("--") => t,
                Ok(Some(t)) => match accepted(&d.name, &t) {
                    Tri::Yes if surely(&d.name, &t) && everywhere_value(&d.name, &t) => t,
                    Tri::Yes => return Ok((Outcome::Unchecked(t), Some(from))),
                    // As if it was `unset`.
                    Tri::No => return self.unset(property),
                    Tri::Unknown => {
                        return Ok(open(format!("no tested browser accepts `{}: {t}`", d.name)));
                    }
                },
                // Not as if it was `unset`.
                Ok(None) if property.starts_with("--") => return Ok((Outcome::Initial, None)),
                Ok(None) => return self.unset(property),
            };
        }
        match text.trim().to_ascii_lowercase().as_str() {
            "inherit" => Err(false),
            "unset" => self.unset(property),
            "initial" => Ok((Outcome::Initial, None)),
            "revert" | "revert-layer" | "revert-rule" => {
                Ok(open(format!("`{text}` is not followed")))
            }
            _ => Ok((Outcome::Set(text), Some(from))),
        }
    }

    fn unset(&self, property: &str) -> Result<Found, bool> {
        match inherits(property) {
            _ if property.starts_with("--") && self.ir.registered => Ok(registered()),
            Tri::Yes => Err(false),
            Tri::No => Ok((Outcome::Initial, None)),
            Tri::Unknown => Ok(open(format!(
                "whether `{property}` is inherited depends on the browser"
            ))),
        }
    }

    /// Nothing in the files sets it. `Err(true)` if the parent decides.
    fn untouched(&self, element: usize, property: &str) -> Result<Found, bool> {
        let up = match self.unset(property) {
            Ok((Outcome::Initial, _)) => return Ok((Outcome::Default(element), None)),
            Ok(found) => return Ok(found),
            Err(_) => Err(true),
        };
        let e = &self.page.nodes[element].element;
        let top = self.page.nodes[element].parent.is_none() && self.page.whole();
        if property.starts_with("--") || top {
            return up;
        }
        let odd = foreign(&self.page, element) || self.page.quirks || e.tag.is_none();
        if odd || styled(e, property) {
            return Ok(open(format!(
                "the browser's own styles for `{}` may set `{property}`",
                name(e)
            )));
        }
        up
    }

    /// `text` with custom properties in place. `None` if one is missing, which
    /// makes the declaration invalid.
    fn substitute(&mut self, text: &str, element: usize) -> Result<Option<String>, String> {
        let tokens = lex(text).tokens;
        let blank = |k: &Kind| matches!(k, Kind::Whitespace | Kind::Comment);
        let mut out = String::new();
        let mut i = 0;
        while let Some(t) = tokens.get(i) {
            if !matches!(&t.kind, Kind::Function(f) if f.eq_ignore_ascii_case("var")) {
                out.push_str(t.span.of(text));
                i += 1;
                continue;
            }
            let mut depth = 0;
            let close = tokens[i..].iter().position(|t| {
                match t.kind {
                    Kind::Open(_) | Kind::Function(_) => depth += 1,
                    Kind::Close(_) => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            let inner = &tokens[i + 1..close.map_or(tokens.len(), |c| i + c)];
            i = close.map_or(tokens.len(), |c| i + c + 1);
            let mut parts = inner.iter().filter(|t| !blank(&t.kind));
            let (Some(first), next) = (parts.next(), parts.next()) else {
                return Ok(None);
            };
            let Kind::Ident(variable) = &first.kind else {
                return Ok(None);
            };
            let fallback = match next {
                None => None,
                Some(c) if c.kind == Kind::Comma => {
                    let end = inner.last().map_or(c.span.end, |t| t.span.end);
                    Some(text[c.span.end..end].trim())
                }
                Some(_) => return Ok(None),
            };
            let new = match (self.variable(element, variable), fallback) {
                (Outcome::Set(v) | Outcome::Unchecked(v), _) => v,
                (Outcome::Open(why), _) => return Err(why),
                (Outcome::Default(_) | Outcome::Initial, None) => return Ok(None),
                (Outcome::Default(_) | Outcome::Initial, Some(f)) => {
                    match self.substitute(f, element)? {
                        Some(v) => v,
                        None => return Ok(None),
                    }
                }
            };
            // Two words next to each other stay two.
            let word = |c: char| c.is_alphanumeric() || "-_%#.+".contains(c);
            let rest = tokens.get(i).map_or("", |t| t.span.of(text));
            if out.ends_with(word) && new.starts_with(word) {
                out.push_str("/**/");
            }
            out.push_str(&new);
            if new.ends_with(word) && rest.starts_with(|c| word(c) || c == '(') {
                out.push_str("/**/");
            }
            if out.len() > MAX_LENGTH {
                return Err("its custom properties make it too long".into());
            }
        }
        Ok(Some(out))
    }

    fn variable(&mut self, element: usize, name: &str) -> Outcome {
        let key = (element, name.to_string());
        match self.known.get(&key) {
            Some(Some((outcome, _))) => return outcome.clone(),
            Some(None) => return Outcome::Open(format!("`{name}` refers to itself")),
            None => {}
        }
        if self.ir.registered {
            return registered().0;
        }
        if self.depth >= MAX_DEPTH {
            return Outcome::Open("its custom properties refer to too many others".into());
        }
        self.known.insert(key.clone(), None);
        self.depth += 1;
        let found = self.value(element, name);
        self.depth -= 1;
        self.known.insert(key, Some(found.clone()));
        let (outcome, from) = found;
        self.variables
            .push((name.to_string(), outcome.clone(), from));
        outcome
    }
}

fn registered() -> Found {
    open("with an `@property`, a custom property may take other values than those written")
}

/// Does an element take this from its parent, if nothing sets it?
pub fn inherits(property: &str) -> Tri {
    if property.starts_with("--") || INHERITED.binary_search(&property).is_ok() {
        Tri::Yes
    } else if UNSURE.binary_search(&property).is_ok() || !is_property(property) {
        Tri::Unknown
    } else {
        Tri::No
    }
}

/// Can the style sheet of a browser set this inherited property here?
fn styled(e: &Element, property: &str) -> bool {
    /// Attributes that stand for styles, on some elements.
    const STYLES: [&str; 15] = [
        "align",
        "nowrap",
        "text",
        "color",
        "face",
        "size",
        "dir",
        "popover",
        "contenteditable",
        "inert",
        "wrap",
        "cellspacing",
        "link",
        "bgcolor",
        "border",
    ];
    let tag = e.tag.as_deref().unwrap_or("").to_ascii_lowercase();
    let own = OWN.binary_search_by_key(&&*tag, |o| o.0);
    // Without an address it is no link, and looks like any other element.
    let link = tag != "a" || e.attrs.iter().any(|a| a.0.eq_ignore_ascii_case("href"));
    let list = |t: &str| ["li", "ol", "ul"].contains(&t);
    link && own.is_ok_and(|i| OWN[i].1.split(' ').any(|p| p == property))
        || e.attrs.iter().any(|(n, _)| {
            STYLES.contains(&n.to_ascii_lowercase().as_str())
                || (list(&tag) && n.eq_ignore_ascii_case("type"))
        })
}

/// As in a selector, for people.
fn name(e: &Element) -> String {
    let mut out = e.tag.clone().unwrap_or_default();
    if let Some((_, id)) = e.attrs.iter().find(|a| a.0.eq_ignore_ascii_case("id")) {
        out += &format!("#{id}");
    }
    for c in e.classes.iter().take(3) {
        out += &format!(".{c}");
    }
    if e.classes.len() > 3 {
        out += "...";
    }
    if out.is_empty() { "*".into() } else { out }
}

impl Traced {
    /// `place` tells where a declaration was written.
    pub fn to_json(&self, ir: &Ir, page: &Page, place: &dyn Fn(usize) -> String) -> Value {
        let show = |outcome: &Outcome, from: &Option<From>| {
            let (kind, text, why) = match outcome {
                Outcome::Set(t) | Outcome::Unchecked(t)
                    if from.is_some_and(|f| f.element != self.subject) =>
                {
                    ("inherited", Some(t), None)
                }
                Outcome::Set(t) | Outcome::Unchecked(t) => ("set", Some(t), None),
                Outcome::Default(_) => ("default", None, None),
                Outcome::Initial => ("initial", None, None),
                Outcome::Open(why) => ("open", None, Some(why)),
            };
            let of = |f: &From| {
                let d = &ir.decls[f.decl];
                json!({
                    "element": name(&page.nodes[f.element].element),
                    "property": d.name,
                    "value": d.value,
                    "selector": ir.rule_of(d).text,
                    "source": place(f.decl),
                })
            };
            json!({
                "kind": kind,
                "text": text,
                "checked": !matches!(outcome, Outcome::Unchecked(_)),
                "open": why,
                "from": from.as_ref().map(of),
                "default": match outcome {
                    Outcome::Default(e) => Some(name(&page.nodes[*e].element)),
                    _ => None,
                },
            })
        };
        let mut v = show(&self.outcome, &self.from);
        let each = |(name, outcome, from): &(String, Outcome, Option<From>)| {
            let mut v = show(outcome, from);
            v["name"] = json!(name);
            v
        };
        v["variables"] = self.variables.iter().map(each).collect();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::build;
    use ubis_syntax::parse;

    /// The value of a property of the element with the class `a`.
    fn of(css: &str, html: &str, property: &str) -> String {
        let mut ir = build(&[(css, &parse(css))]);
        let mut page = Page::read(html).unwrap();
        page.select(".a").unwrap();
        ir.attach(&page);
        match trace(&ir, &page, property).outcome {
            Outcome::Set(v) => v,
            Outcome::Unchecked(v) => format!("{v}?"),
            Outcome::Default(_) => "(default)".into(),
            Outcome::Initial => "(initial)".into(),
            Outcome::Open(why) => format!("? {why}"),
        }
    }

    #[test]
    fn values_are_followed() {
        let page = "<!doctype html><html><body><p class=a></p></body></html>";
        for (css, want) in [
            (".a{color:red}", "red"),
            ("body{color:red}", "red"),
            ("body{color:red} .a{color:initial}", "(initial)"),
            ("body{color:red} .a{color:unset}", "red"),
            ("body{color:red} .a{color:inherit}", "red"),
            ("", "(default)"),
            (":root{--x:red} .a{color:var(--x)}", "red"),
            (
                ":root{--x:red} body{color:var(--x);--x:tan} .a{--x:blue}",
                "tan",
            ),
            (".a{color:var(--x,var(--y,red))}", "red"),
            ("body{color:tan} .a{color:var(--x)}", "tan"),
            (
                "body{color:tan} .a{color:var(--x);--x:1px}",
                "? no tested browser accepts `color: 1px`",
            ),
            ("body{color:tan} .a{color:var(--x, inherit)}", "tan"),
            (".a{--x:initial;color:var(--x,red)}", "red"),
            (".a{--r:1;color:rgb(var(--r) 2 3)}", "rgb(1 2 3)"),
            (
                ".a{--r:red;color:color-mix(in srgb,var(--r),tan)}",
                "color-mix(in srgb,red,tan)?",
            ),
            (".a{--r:1;color:rgb(var(--r) 2)}", "(default)"),
            ("body{--x:red} .a{--x:var(--y);color:var(--x,tan)}", "tan"),
            (
                "body{color:red} .a:hover{color:tan}",
                "? which declaration of `color` counts for `p.a` is open",
            ),
            (
                ".a{--x:var(--y);--y:var(--x);color:var(--x)}",
                "? `--x` refers to itself",
            ),
        ] {
            assert_eq!(of(css, page, "color"), want, "{css}");
        }
        assert_eq!(of("body{margin:1px}", page, "margin-left"), "(default)");
        assert_eq!(
            of("body{margin:1px} .a{margin:inherit}", page, "margin-left"),
            "1px"
        );
        // Each doubles the one before.
        let mut css = String::from(".a{--v0:xx;color:var(--v40)}");
        for i in 1..=40 {
            css += &format!(".a{{--v{i}:var(--v{0})var(--v{0})}}", i - 1);
        }
        assert!(of(&css, page, "color").contains("too long"));
    }

    #[test]
    fn styles_in_attributes() {
        for (css, html, want) in [
            (".a{color:red}", "<p class=a style='color:tan'></p>", "tan"),
            (
                ".a{color:red!important}",
                "<p class=a style='color:tan'></p>",
                "red",
            ),
            (
                "@layer x{.a{color:red!important}}",
                "<p class=a style='color:tan!important'></p>",
                "tan",
            ),
            ("", "<div style='color:tan'><p class=a></p></div>", "tan"),
            (
                "",
                "<div style='--x:tan'><p class=a style='color:var(--x)'></p></div>",
                "tan",
            ),
        ] {
            let page = format!("<!doctype html><html><body>{html}</body></html>");
            assert_eq!(of(css, &page, "color"), want, "{html}");
        }
        for html in [
            "<p class=a style='color:tan&hellip;'></p>",
            "<p class=a style='color:tan} b {'></p>",
        ] {
            let page = format!("<!doctype html><html><body>{html}</body></html>");
            assert!(
                of(".a{color:red}", &page, "color").starts_with('?'),
                "{html}"
            );
        }
    }

    #[test]
    fn browsers_have_styles_too() {
        let ask = |html: &str| {
            let page = format!("<!doctype html><html><body>{html}</body></html>");
            of("body{color:red}", &page, "color")
        };
        assert!(ask("<button class=a></button>").starts_with("? the browser's own"));
        assert!(ask("<font color=blue><b class=a></b></font>").starts_with('?'));
        assert_eq!(ask("<section><b class=a></b></section>"), "red");
        // Without a doctype there are more of them.
        let old = "<html><body><p class=a></p></body></html>";
        assert!(of("html{color:red}", old, "color").starts_with('?'));
        // Of a part of a page, not everything is known.
        assert!(of("", "<div><p class=a></p></div>", "color").contains("around `div`"));
    }
}
