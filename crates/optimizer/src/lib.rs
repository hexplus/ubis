//! Conservative rewrites of ordinary CSS.
//!
//! The rewrites edit the source text in place, so everything untouched stays
//! byte for byte the same. The result is then parsed again and handed to the
//! kernel's verifier together with the input; if the verifier objects, the
//! input is returned unchanged. `docs/safety-model.md` has the argument.

use std::collections::{BTreeSet, HashMap};
use ubis_cascade::verify;
use ubis_syntax::selector::parse_list;
use ubis_syntax::{
    AtRule, Declaration, Item, Kind, Sheet, Span, StyleRule, Token, lex, normalize, parse,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewriteRule {
    /// OPT001: a declaration repeated later for the same selector.
    ShadowedTwin,
    /// OPT002: a rule with no declarations.
    EmptyRule,
    /// OPT003: neighbouring rules with the same selector.
    MergeAdjacent,
}

impl RewriteRule {
    pub fn id(self) -> &'static str {
        match self {
            RewriteRule::ShadowedTwin => "OPT001",
            RewriteRule::EmptyRule => "OPT002",
            RewriteRule::MergeAdjacent => "OPT003",
        }
    }

    pub fn justification(self) -> &'static str {
        match self {
            RewriteRule::ShadowedTwin => {
                "an identical declaration follows in the same block for the same selector, \
                 so this one can never win"
            }
            RewriteRule::EmptyRule => "a rule without declarations has no effect on rendering",
            RewriteRule::MergeAdjacent => {
                "nothing lies between the two rules and the selector is the same, \
                 so declaration order is unchanged"
            }
        }
    }
}

/// One applied rewrite. Spans refer to the input.
#[derive(Clone, Debug)]
pub struct Record {
    pub rule: RewriteRule,
    pub span: Span,
    /// The declaration or rule that makes the rewrite valid.
    pub because_of: Option<Span>,
}

#[derive(Clone, Debug)]
pub struct Skipped {
    pub span: Span,
    /// Because of this, nothing in the file was rewritten.
    pub whole_file: bool,
    pub reason: &'static str,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub css: String,
    pub records: Vec<Record>,
    pub skipped: Vec<Skipped>,
    /// Set when the verifier refused the result; `css` is then the input.
    /// This is a bug in the optimizer, not in the stylesheet.
    pub rejected: Option<String>,
}

pub fn optimize(src: &str) -> Outcome {
    let sheet = parse(src);
    let mut out = Outcome {
        css: src.into(),
        records: Vec::new(),
        skipped: Vec::new(),
        rejected: None,
    };
    let unclosed = sheet.unclosed.first().map(|s| {
        let reason =
            "this is never closed, so what follows it is unclear; the file was left as it is";
        (*s, reason)
    });
    let too_deep = sheet.too_deep.first().map(|s| {
        let reason = "this is nested too deeply to read; the file was left as it is";
        (*s, reason)
    });
    if let Some((span, reason)) = unclosed.or(too_deep) {
        out.skipped.push(Skipped {
            span,
            whole_file: true,
            reason,
        });
        return out;
    }
    let mut p = Planner {
        src,
        edits: Vec::new(),
        out: &mut out,
    };
    let headers = sheet.items.iter().rposition(is_header).unwrap_or(0);
    p.list(&sheet.items, headers);
    let edits = std::mem::take(&mut p.edits);
    let css = apply(src, edits);
    match check(src, &sheet, &css) {
        Ok(()) => out.css = css,
        Err(r) => {
            out.records.clear();
            out.rejected = Some(r);
        }
    }
    out
}

/// Independent of how `after` was produced.
pub fn validate(before: &str, after: &str) -> Result<(), String> {
    check(before, &parse(before), after)
}

fn check(before: &str, sheet: &Sheet, after: &str) -> Result<(), String> {
    let (a, b) = (flatten(before, sheet), flatten(after, &parse(after)));
    let a: Vec<_> = a.iter().map(Event::view).collect();
    let b: Vec<_> = b.iter().map(Event::view).collect();
    verify::verify(&a, &b).map_err(|r| format!("{r:?}"))?;
    // Rules without declarations leave no event; see `mentions_box`.
    let kept = pseudo_rules(after, &parse(after).items);
    match pseudo_rules(before, &sheet.items).difference(&kept).next() {
        Some(s) => Err(format!("no rule for `{s}` is left")),
        None => Ok(()),
    }
}

/// Selectors of plain rules that target a pseudo-element.
fn pseudo_rules(src: &str, items: &[Item]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for item in items {
        match item {
            Item::Style(r) if is_flat(r) => {
                let text = normalize(r.prelude.of(src));
                if has_pseudo_element(&text) {
                    out.insert(text);
                }
            }
            Item::At(r) if is_transparent(r) => {
                // Keep blocks apart: a mention under `@media` is conditional.
                let inner = pseudo_rules(src, &r.items);
                let head = format!("@{} {}", r.name, r.prelude.of(src));
                out.extend(inner.into_iter().map(|s| format!("{head} / {s}")));
            }
            _ => {}
        }
    }
    out
}

struct Planner<'a> {
    src: &'a str,
    edits: Vec<(Span, &'static str)>,
    out: &'a mut Outcome,
}

impl Planner<'_> {
    /// One block's worth of siblings. Rules before `items[headers]` are kept
    /// even when empty, because they may be what disables that at-rule.
    fn list(&mut self, items: &[Item], headers: usize) {
        // Last occurrence of each declaration, by selector and content.
        type Key = (String, String, String, bool);
        let mut last: HashMap<Key, Span> = HashMap::new();
        let src = self.src;
        let key = |selector: &str, d: &Declaration| -> Key {
            (
                selector.into(),
                d.name.clone(),
                normalize(d.value.of(src)),
                d.important,
            )
        };
        let mut texts: Vec<Option<(String, &StyleRule)>> = Vec::new();
        for item in items {
            texts.push(match item {
                Item::Style(r) if is_flat(r) => {
                    let text = normalize(r.prelude.of(self.src));
                    for d in declarations(r) {
                        last.insert(key(&text, d), d.span);
                    }
                    Some((text, r))
                }
                Item::Style(r) => {
                    self.out.skipped.push(Skipped {
                        span: r.prelude,
                        whole_file: false,
                        reason: "contains nested rules or invalid content; kept as written",
                    });
                    None
                }
                _ => None,
            });
        }

        let mut dead_rule = vec![false; items.len()];
        for (i, entry) in texts.iter().enumerate() {
            let Some((text, r)) = entry else { continue };
            let mut alive = 0;
            for d in declarations(r) {
                let twin = last[&key(text, d)];
                // A comment may be a licence or a directive; leave what has it.
                if twin == d.span || d.span.of(self.src).contains("/*") {
                    alive += 1;
                    continue;
                }
                self.edits.push((self.widen(d.span, r.body.start), ""));
                self.out.records.push(Record {
                    rule: RewriteRule::ShadowedTwin,
                    span: d.span,
                    because_of: Some(twin),
                });
            }
            // The same for a rule with a comment. And an empty `::before` rule is
            // observable: Firefox reports different computed styles for a
            // pseudo-element no rule mentions.
            let mentions_box = r.items.is_empty() && has_pseudo_element(text);
            let removable = i >= headers && !mentions_box;
            if alive == 0 && removable && !r.span.of(self.src).contains("/*") {
                dead_rule[i] = true;
                self.edits.push((self.widen(r.span, 0), ""));
                self.out.records.push(Record {
                    rule: RewriteRule::EmptyRule,
                    span: r.span,
                    because_of: None,
                });
            }
        }

        // Neighbours among the rules that are left.
        let mut previous: Option<(&str, &StyleRule)> = None;
        for (i, item) in items.iter().enumerate() {
            if dead_rule[i] {
                continue;
            }
            let Some((text, r)) = &texts[i] else {
                previous = None;
                if let Item::At(a) = item
                    && is_transparent(a)
                {
                    self.list(&a.items, 0);
                }
                continue;
            };
            if let Some((t, before)) = previous
                && t == text
            {
                let gap = Span::new(before.body.end, r.body.start);
                if !gap.of(self.src).contains("/*") {
                    self.edits
                        .retain(|(s, _)| s.start < gap.start || s.end > gap.end);
                    // Tokens, because `\;` does not end a declaration.
                    let body = lex(before.body.of(self.src)).tokens;
                    let blank = |t: &&Token| matches!(t.kind, Kind::Whitespace | Kind::Comment);
                    let end = body.iter().rev().find(|t| !blank(t));
                    let open = end.is_some_and(|t| t.kind != Kind::Semicolon);
                    self.edits.push((gap, if open { ";" } else { "" }));
                    self.out.records.push(Record {
                        rule: RewriteRule::MergeAdjacent,
                        span: r.span,
                        because_of: Some(before.span),
                    });
                }
            }
            previous = Some((text, r));
        }
    }

    /// Include the whitespace before a removed piece.
    fn widen(&self, s: Span, floor: usize) -> Span {
        let before = &self.src[floor..s.start];
        Span::new(floor + before.trim_end().len(), s.end)
    }
}

fn declarations(r: &StyleRule) -> impl Iterator<Item = &Declaration> {
    r.items.iter().filter_map(|i| {
        if let Item::Declaration(d) = i {
            Some(d)
        } else {
            None
        }
    })
}

/// Also true when the selector is outside the model.
fn has_pseudo_element(selector: &str) -> bool {
    parse_list(selector, None).map_or(true, |l| l.iter().any(|s| s.pseudo_element.is_some()))
}

fn is_flat(r: &StyleRule) -> bool {
    r.items.iter().all(|i| matches!(i, Item::Declaration(_)))
}

/// Group rules whose contents take part in the cascade like any other rule.
fn is_transparent(r: &AtRule) -> bool {
    r.body.is_some()
        && matches!(
            r.name.as_str(),
            "media" | "supports" | "container" | "layer"
        )
}

/// At-rules that browsers ignore unless they come first. `@charset` is one
/// only at the very first byte.
fn is_header(item: &Item) -> bool {
    matches!(item, Item::At(r) if matches!(r.name.as_str(), "charset" | "import" | "namespace"))
}

fn apply(src: &str, mut edits: Vec<(Span, &'static str)>) -> String {
    edits.sort_by_key(|(s, _)| (s.start, s.end));
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for (span, text) in edits {
        if span.end <= at {
            continue; // inside something already removed
        }
        out.push_str(&src[at..span.start.max(at)]);
        out.push_str(text);
        at = span.end;
    }
    out + &src[at..]
}

enum Event {
    Declaration {
        block: u32,
        selector: String,
        name: String,
        value: String,
        important: bool,
    },
    Other(String),
    Header {
        text: String,
        after: String,
    },
}

impl Event {
    fn view(&self) -> verify::Event<'_> {
        match self {
            Event::Other(s) => verify::Event::Other(s),
            Event::Header { text, after } => verify::Event::Header { text, after },
            Event::Declaration {
                block,
                selector,
                name,
                value,
                important,
            } => verify::Event::Declaration(verify::Declaration {
                block: *block,
                selector,
                name,
                value,
                important: *important,
            }),
        }
    }
}

fn flatten(src: &str, sheet: &Sheet) -> Vec<Event> {
    fn walk(src: &str, items: &[Item], block: u32, next: &mut u32, out: &mut Vec<Event>) {
        for item in items {
            match item {
                Item::Style(r) if is_flat(r) => {
                    let selector = normalize(r.prelude.of(src));
                    out.extend(declarations(r).map(|d| Event::Declaration {
                        block,
                        selector: selector.clone(),
                        name: d.name.clone(),
                        value: normalize(d.value.of(src)),
                        important: d.important,
                    }));
                }
                Item::At(r) if is_transparent(r) => {
                    out.push(Event::Other(format!("@{} {}{{", r.name, r.prelude.of(src))));
                    *next += 1;
                    walk(src, &r.items, *next, next, out);
                    out.push(Event::Other("}".into()));
                }
                other => out.push(Event::Other(other.span().of(src).to_string())),
            }
        }
    }
    let mut out = Vec::new();
    let mut next = 0;
    let mut before = BTreeSet::new();
    let mut listed = BTreeSet::new();
    for item in &sheet.items {
        if let Item::Style(r) = item {
            before.insert(normalize(r.prelude.of(src)));
        }
        if is_header(item) {
            // Only what is new since the previous one, to stay linear.
            let new: Vec<String> = before.difference(&listed).cloned().collect();
            out.push(Event::Header {
                text: item.span().of(src).to_string(),
                after: new.join("{}"),
            });
            listed.extend(new);
        } else {
            walk(src, std::slice::from_ref(item), 0, &mut next, &mut out);
        }
    }
    if !sheet.unclosed.is_empty() || !sheet.too_deep.is_empty() {
        out.push(Event::Other(format!("unparsable: {src}")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(src: &str) -> String {
        let o = optimize(src);
        assert_eq!(o.rejected, None, "{src}");
        // Nothing left to do on a second run.
        assert_eq!(optimize(&o.css).css, o.css, "{src}");
        o.css
    }

    #[test]
    fn rewrites() {
        for (src, want) in [
            (".a{x:1}.b{x:2}.a{x:1}", ".b{x:2}.a{x:1}"),
            (".a{x:1;y:2;x:1}", ".a{y:2;x:1}"),
            (".a{x:1}\n.a{y:2}", ".a{x:1;y:2}"),
            (".a{x:1;}\n\n.a{y:2}", ".a{x:1;y:2}"),
            (".a{x:1}.b{}.a{y:2}", ".a{x:1;y:2}"),
            (r".a{x:1\; }.a{y:2}", r".a{x:1\; ;y:2}"),
            (".a{x:1}.a{x:1}", ".a{x:1}"),
            (
                ".a , .b{x:1} .c{x:3} .a , .b{x : 1}",
                " .c{x:3} .a , .b{x : 1}",
            ),
            (
                "@media print{.a{x:1}.b{x:2}.a{x:1}}",
                "@media print{.b{x:2}.a{x:1}}",
            ),
        ] {
            assert_eq!(opt(src), want, "{src}");
        }
    }

    /// Browsers ignore these at-rules after a style rule, even an empty one.
    #[test]
    fn ignored_headers_stay_ignored() {
        for src in [
            ".a{}@import 'x';",
            ".a{} @IMPORT url(x);",
            ".a{}@namespace url(x);",
            ".a{}@charset \"utf-16le\";",
            "@import 'x';.a{}@import 'y';",
            ".a{}@media print{}@import 'x';",
            ".a{}@import 'x';@import 'y';",
        ] {
            assert_eq!(opt(src), src);
            assert!(validate(src, &src.replace(".a{}", "")).is_err(), "{src}");
        }
        for (src, want) in [
            // A rule may lose its declarations, or merge, but not disappear.
            (".a{x:1}@import 'x';.a{x:1}", ".a{}@import 'x';.a{x:1}"),
            (".a{x:1}.a{y:1}@import 'x';", ".a{x:1;y:1}@import 'x';"),
            // Nothing changes for headers that already come first.
            ("@import 'x';.a{}.b{x:1}", "@import 'x';.b{x:1}"),
        ] {
            assert_eq!(opt(src), want, "{src}");
        }
        assert!(validate(".a{x:1}@import 'x';.a{x:1}", "@import 'x';.a{x:1}").is_err());
        // An invalid selector would not disable it, so another is no substitute.
        assert!(validate(".a{}.b:x{}@import 'x';", ".b:x{}@import 'x';").is_err());
    }

    #[test]
    fn leaves_everything_else_alone() {
        for src in [
            "",
            ".a{color:red;color:oklch(.6 .2 30)}", // fallback
            ".a{x:1}.b{x:2}.a{x:3}",               // order matters
            ".a{x:1!important}.b{y:1}.a{x:1}",     // importance
            ".a{x:1}@media print{.a{x:1}}",        // other block
            "@layer p{.a{x:1}}@layer q{.b{x:2}}@layer p{.a{x:1}}",
            "@media print{.a{x:1}}.b{x:2}@media print{.a{x:1}}",
            ".a{x:1}.b,.a{x:1}", // other selector list
            ".a{x:1}/* keep */.a{y:2}",
            ".a{/*! licence */}",
            ".a{x:1;&:hover{x:2}}.b{x:3}.a{x:1;&:hover{x:2}}", // nested
            "@font-face{src:a}@font-face{src:a}",
            "@keyframes k{0%{x:1}0%{x:1}}",
            ".a{x:url(a;b)}.b{content:'}'}",
            ".a::before{}",  // see mentions_box
            ".a{x:1}.a{x:1", // unclosed
            ".a{}/* x",
            "<!-- @import 'x';",
        ] {
            assert_eq!(opt(src), src);
        }
    }

    /// Browsers read on past a stray `;` to the next `{`. A piece left behind
    /// would swallow the rule after it.
    #[test]
    fn malformed_rules_are_not_cut_up() {
        for src in [
            ".b{x:1};.a{}.c{x:2}",
            "@layer p{.bad@x;:nope{}.c{x:2}}",
            "@media print{x:1;.a{}.c{x:2}}",
        ] {
            assert_eq!(opt(src), src);
        }
        assert_eq!(
            opt("<!-- @import 'x'; .a{} .c{x:2}"),
            "<!-- @import 'x'; .c{x:2}"
        );
    }

    #[test]
    fn validator_is_independent_of_the_optimizer() {
        let v = |a: &str, b: &str| validate(a, b).is_ok();
        assert!(v(".a{x:1} .b{x:2} .a{x:1}", ".b{x:2} .a{x:1}"));
        assert!(v(".a{}", "") && !v(".a:before{}", ""));
        for bad in [
            ".a{x:1} .b{x:2}",         // dropped the live twin
            ".a{x:1} .a{x:1} .b{x:2}", // reordered
            ".b{x:2} .a,.z{x:1}",      // changed selector
            ".b{x:2} @media all{.a{x:1}}",
            ".b{x:2} .a{x:1 !important}",
            ".b{x:2} .a{x:1",
            "",
        ] {
            assert!(!v(".a{x:1} .b{x:2} .a{x:1}", bad), "{bad}");
        }
    }
}
