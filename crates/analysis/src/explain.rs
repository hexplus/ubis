//! "Which declaration wins, and why?" for one described element.

use crate::ir::{Decl, Ir, NOT_LOADED, Namespace};
pub use crate::matching::is_state;
use crate::matching::{doubts, matches, matches_in, settle, valid_in};
use crate::page::Page;
use crate::states::foreign;
use crate::support::{everywhere, everywhere_value};
use crate::validity::accepted;
use serde_json::{Value, json};
use std::cmp::{Ordering, Reverse};
use std::collections::BTreeSet;
use ubis_cascade::Tri;
use ubis_cascade::precedence::{Criterion, Layer, Precedence, Proximity, compare};
use ubis_cascade::property::{overlap, overlap_horizontal};
use ubis_cascade::selector::{AttrOp, Complex, Simple, Specificity, intersect};
use ubis_syntax::evaluate_supports;

/// The element being asked about. Attributes in `absent` are known to be
/// missing; anything not mentioned is open.
#[derive(Clone, Debug, Default)]
pub struct Element {
    pub tag: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<(String, String)>,
    pub absent: Vec<String>,
    /// Names of `attrs` whose value is not known after all.
    pub unclear: Vec<String>,
    /// Classes the element is known not to have. Rules that require one are
    /// about other elements and are left out of the explanation.
    pub absent_classes: Vec<String>,
    /// Also known to be missing, but rules that require one are shown as not
    /// applying: variants that were not chosen.
    pub unselected: Vec<String>,
    /// Leave out rules for other components: those that need a class or ID not
    /// given here, and name nothing that is.
    pub closed: bool,
    /// Nothing but what is described here: other classes and attributes are
    /// known to be missing.
    pub exact: bool,
    /// The elements around it, from the inside out. What is above the last one
    /// is open, unless that is `html`. Their own `parents` are not used.
    pub parents: Vec<Element>,
    /// Pseudo-classes that are known to match, or not to.
    pub states: Vec<(String, bool)>,
    /// `:hover`, `:active` and `:focus` do not match, here and on the parents,
    /// where `states` does not say or imply otherwise.
    pub quiet: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applies {
    /// For every element fitting the description, in every state.
    Always,
    /// Depends on state, environment, or details not given.
    Sometimes,
    Never,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    /// Index into [`Ir::decls`].
    pub decl: usize,
    pub applies: Applies,
    pub precedence: Precedence,
    /// Whether the property write is certain, or depends on writing mode.
    pub writes: Tri,
    /// The criterion by which the next stronger applicable candidate beats
    /// this one.
    pub loses_by: Option<Criterion>,
    /// The model cannot say whether this or the default winner is stronger.
    pub undecided: bool,
    /// Why it never applies.
    pub never: &'static str,
    /// Part of the selector that some browsers do not know, which drop the rule.
    pub doubt: Option<String>,
    /// No tested browser accepts the declaration, but a newer one may.
    pub refused: bool,
}

#[derive(Clone, Debug)]
pub struct Explanation {
    /// Strongest first; those that never apply come last.
    pub candidates: Vec<Candidate>,
    /// Position of the declaration that wins when no conditional candidate
    /// above it applies.
    pub default_winner: Option<usize>,
    /// Something that could decide the outcome is outside the model.
    pub incomplete: bool,
    /// Declarations in rules whose selector could not be read.
    pub unread: Vec<usize>,
    /// Rules that set the property, but for other components.
    pub left_out: usize,
}

/// How much an explanation settles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The default winner wins, always.
    Wins,
    /// Nothing sets the property: it is inherited, or the browser's default.
    Unset,
    /// One of the candidates down to the default winner, or `Unset` if there
    /// is none. Which one depends on what is said about each.
    Depends,
    /// The model cannot tell.
    Undecided,
}

impl Answer {
    pub fn as_str(self) -> &'static str {
        match self {
            Answer::Wins => "wins",
            Answer::Unset => "unset",
            Answer::Depends => "depends",
            Answer::Undecided => "undecided",
        }
    }
}

impl Explanation {
    pub fn answer(&self) -> Answer {
        let first = self.candidates.first();
        if self.incomplete {
            Answer::Undecided
        } else if first.is_none_or(|c| c.applies == Applies::Never) {
            Answer::Unset
        } else if self.default_winner == Some(0) {
            Answer::Wins
        } else {
            Answer::Depends
        }
    }

    /// Everything there is to say, in words. `place` tells where the
    /// declaration with this index was written.
    pub fn to_json(&self, ir: &Ir, property: &str, place: &dyn Fn(usize) -> String) -> Value {
        let row = |(i, c): (usize, &Candidate)| {
            let d = &ir.decls[c.decl];
            let r = ir.rule_of(d);
            json!({
                "role": self.role(i),
                "property": d.name,
                "value": d.value,
                "important": d.important,
                "selector": r.text,
                "specificity": c.precedence.specificity
                    .filter(|_| r.element.is_none()).map(|s| s.to_string()),
                "conditions": r.conditions.iter().map(|c| &c.text).collect::<Vec<_>>(),
                "source": place(c.decl),
                "because": c.because(),
                "certainWrite": c.writes == Tri::Yes,
            })
        };
        let imports = ir.unmodeled.iter().filter(|u| u.reason == NOT_LOADED);
        let unread = |d: &usize| format!("{}: {}", place(*d), ir.rule_of(&ir.decls[*d]).text);
        json!({
            "version": 1,
            "property": property,
            "answer": self.answer().as_str(),
            "candidates": self.candidates.iter().enumerate().map(row).collect::<Vec<_>>(),
            "incomplete": self.incomplete,
            "importsNotLoaded": imports.count(),
            "notRead": self.unread.iter().map(unread).collect::<Vec<_>>(),
            "rulesForOtherClasses": self.left_out,
        })
    }

    fn role(&self, i: usize) -> &'static str {
        let c = &self.candidates[i];
        match c.applies {
            Applies::Never => "cannot apply",
            _ if c.undecided => "undecided",
            _ if Some(i) == self.default_winner => "wins",
            _ if self.default_winner.is_none_or(|w| i < w) => "wins when it applies",
            _ => "overridden",
        }
    }
}

impl Candidate {
    fn because(&self) -> String {
        match (self.applies, self.loses_by) {
            (Applies::Never, _) => self.never.to_string(),
            _ if self.undecided => {
                "it depends on layer order, on which `@scope` is nearer, or on a selector that is not modeled"
                    .to_string()
            }
            (Applies::Sometimes, _) if self.refused => {
                "no tested browser accepts it, so it only counts in one that does".to_string()
            }
            (Applies::Sometimes, _) if self.doubt.is_some() => {
                self.doubt.clone().unwrap_or_default()
            }
            (_, Some(by)) => format!("ranks below the one above by {}", by.as_str()),
            _ => String::new(),
        }
    }
}

pub fn explain(ir: &Ir, element: &Element, property: &str) -> Explanation {
    explain_in(ir, Page::from(element), property)
}

const SKIPPED: &str = "the browser skips it, because it does not accept the value";

/// Does the browser accept a declaration? With what to say if that is open
/// because only some browsers do.
fn taken(ir: &Ir, d: &Decl, property: &str) -> (Tri, Option<String>) {
    let taken = accepted(&d.name, &d.value);
    // Who asks about `-webkit-line-clamp` has a browser that knows it.
    let everywhere = if d.name == property {
        everywhere_value(&d.name, &d.value)
    } else {
        everywhere(&d.name, &d.value)
    };
    if taken != Tri::Yes || everywhere || ir.modern {
        return (taken, None);
    }
    let test = format!("{}: {}", d.name, d.value);
    let given = ir.given.as_ref();
    match given.map_or(Tri::Unknown, |g| evaluate_supports(&format!("({test})"), g)) {
        Tri::Unknown => {
            let why =
                format!("not every browser accepts it; if yours does, add --supports \"{test}\"");
            (Tri::Unknown, Some(why))
        }
        said => (said, None),
    }
}

/// Like [`explain`], for the element selected in a page.
pub fn explain_in(ir: &Ir, mut page: Page, property: &str) -> Explanation {
    settle(&mut page);
    explain_settled(ir, &page, property)
}

pub(crate) fn explain_settled(ir: &Ir, page: &Page, property: &str) -> Explanation {
    let element = &page.nodes[page.subject].element;
    let mut facts: Vec<Simple> = Vec::new();
    facts.extend(
        element
            .tag
            .iter()
            .map(|t| Simple::Type(t.to_ascii_lowercase())),
    );
    facts.extend(element.classes.iter().map(|c| Simple::Class(c.clone())));
    let attr = |name: &str, op, value: &str| Simple::Attr {
        name: name.to_ascii_lowercase(),
        op,
        value: value.to_string(),
        ignore_case: None,
    };
    facts.extend(
        element
            .attrs
            .iter()
            // The classes are in there already.
            .filter(|(n, _)| !n.eq_ignore_ascii_case("class"))
            .map(|(n, v)| match element.unclear.contains(n) {
                true => attr(n, AttrOp::Exists, ""),
                false => attr(n, AttrOp::Equals, v),
            }),
    );
    facts.extend(
        element
            .absent
            .iter()
            .map(|n| Simple::Not(vec![Complex::simple(vec![attr(n, AttrOp::Exists, "")])])),
    );
    let without: Vec<Simple> = element
        .absent_classes
        .iter()
        .map(|c| Simple::Not(vec![Complex::simple(vec![Simple::Class(c.clone())])]))
        .collect();
    facts.extend(without.iter().cloned());
    facts.extend(
        element
            .unselected
            .iter()
            .map(|c| Simple::Not(vec![Complex::simple(vec![Simple::Class(c.clone())])])),
    );
    let subject = Complex::simple(facts.clone());
    let unrelated = Complex::simple(without);

    // Vertical text needs `writing-mode`, which no browser sets by itself.
    let horizontal = !ir.decls.iter().any(|d| {
        d.name.ends_with("writing-mode") && !d.value.eq_ignore_ascii_case("horizontal-tb")
    });

    let mut line = std::iter::once(page.subject).chain(page.above(page.subject));
    let line_is_foreign = line.any(|x| foreign(page, x));

    let custom = property.starts_with("--");
    let mut unread = Vec::new();
    let mut left_out = BTreeSet::new();
    let mut candidates = Vec::new();
    for (i, d) in ir.decls.iter().enumerate() {
        // No other property sets a custom one, not even `all`.
        if custom && d.name != property {
            continue;
        }
        let writes = if horizontal {
            overlap_horizontal(&d.name, property)
        } else {
            overlap(&d.name, property)
        };
        // `_height`: a trick for browsers of long ago. No property starts so.
        if writes == Tri::No || d.name.starts_with('_') {
            continue;
        }
        let rule = ir.rule_of(d);
        if let Some(e) = rule.element {
            if e == page.subject {
                let (taken, some) = taken(ir, d, property);
                candidates.push(Candidate {
                    decl: i,
                    applies: match taken {
                        Tri::Yes => Applies::Always,
                        Tri::Unknown => Applies::Sometimes,
                        Tri::No => Applies::Never,
                    },
                    precedence: ir.precedence(d, &Complex::simple(vec![Simple::Universal])),
                    writes,
                    loses_by: None,
                    undecided: false,
                    never: SKIPPED,
                    refused: taken == Tri::Unknown && some.is_none(),
                    doubt: some,
                });
            }
            continue;
        }
        if rule.invalid {
            continue;
        }
        let Some(selectors) = &rule.selectors else {
            unread.push(i);
            continue;
        };
        if selectors
            .iter()
            .all(|s| intersect(s, &unrelated).result == Tri::No)
        {
            continue;
        }
        if element.closed && selectors.iter().all(|s| elsewhere(s, element, &facts)) {
            // Of an element described in full, there is nothing to add.
            if !element.exact {
                left_out.insert(d.rule);
            }
            continue;
        }
        // The strongest selector of the list that matches is what counts. That
        // can be one for some states and a weaker one for all.
        // A browser that does not know one of them drops the rule.
        let scopes: Option<Vec<_>> = rule.scopes.iter().map(Option::as_ref).collect();
        let scopes = scopes.filter(|s| !s.is_empty());
        let lists = scopes.iter().flatten().flat_map(|s| [&s.root, &s.limit]);
        let lists: Vec<&Complex> = selectors.iter().chain(lists.flatten()).collect();
        let kept = lists
            .iter()
            .fold(Tri::Yes, |r, s| r.and(valid_in(s, &ir.known, ir.modern)));
        let in_namespace = match rule.namespace {
            None => true,
            Some(Namespace::Html) => !line_is_foreign,
            Some(Namespace::Other) => false,
        };
        let (taken, some) = taken(ir, d, property);
        let certain =
            in_namespace && rule.holds == Tri::Yes && kept == Tri::Yes && taken == Tri::Yes;
        let doubt = || {
            let mut parts = Vec::new();
            for s in &lists {
                doubts(s, &mut parts);
            }
            let open = |p: &String| !ir.known.iter().any(|k| k.0 == *p);
            let part = parts.into_iter().find(open)?;
            Some(format!(
                "browsers that do not know `{part}` drop the rule; if yours does, add --supports \"selector({part})\""
            ))
        };
        let mut outside = false;
        let mut found: Vec<(Applies, Precedence)> = Vec::new();
        for s in selectors {
            let mut precedence = ir.precedence(d, s);
            let anywhere = matches(s, page, page.subject);
            let hit = match &scopes {
                Some(scopes) => {
                    let (hit, proximity) = matches_in(s, scopes, page);
                    precedence.proximity = proximity;
                    outside |= hit == Tri::No && anywhere != Tri::No;
                    hit
                }
                // One that cannot be read.
                None if !rule.scopes.is_empty() => anywhere.and(Tri::Unknown),
                None if anywhere == Tri::Unknown && always(s, &facts) => Tri::Yes,
                None => anywhere,
            };
            let excluded = hit == Tri::No || intersect(s, &subject).result == Tri::No;
            let dropped = rule.holds == Tri::No || kept == Tri::No || taken == Tri::No;
            let applies = if excluded || dropped {
                Applies::Never
            } else if certain && hit == Tri::Yes {
                Applies::Always
            } else {
                Applies::Sometimes
            };
            found.push((applies, precedence));
        }
        let strongest = |a: Applies| {
            let of = found.iter().filter(|f| f.0 == a);
            of.map(|f| f.1).max_by_key(strength)
        };
        let always = strongest(Applies::Always);
        let sometimes = strongest(Applies::Sometimes)
            .filter(|s| always.is_none_or(|a| strength(&a) < strength(s)));
        let never = strongest(Applies::Never).filter(|_| always.or(sometimes).is_none());
        for (applies, precedence) in [
            (Applies::Always, always),
            (Applies::Sometimes, sometimes),
            (Applies::Never, never),
        ] {
            candidates.extend(precedence.map(|precedence| Candidate {
                decl: i,
                applies,
                precedence,
                writes,
                loses_by: None,
                undecided: false,
                never: if rule.holds == Tri::No {
                    "the condition around it does not hold"
                } else if kept == Tri::No {
                    "the browser does not know a part of its selector"
                } else if outside {
                    "this element is not in its `@scope`"
                } else if taken == Tri::No {
                    SKIPPED
                } else {
                    "its selector excludes this element"
                },
                doubt: match applies {
                    Applies::Sometimes if kept == Tri::Unknown && !ir.modern => doubt(),
                    Applies::Sometimes => some.clone(),
                    _ => None,
                },
                refused: taken == Tri::Unknown && some.is_none(),
            }));
        }
    }

    candidates.sort_by_key(|c| (c.applies == Applies::Never, Reverse(rank(&c.precedence))));
    let live = candidates
        .iter()
        .take_while(|c| c.applies != Applies::Never)
        .count();
    let default_winner = candidates
        .iter()
        .position(|c| c.applies == Applies::Always && c.writes == Tri::Yes);
    let mut incomplete = ir.unclear.contains(&page.subject);
    for i in 1..live {
        match compare(&candidates[i - 1].precedence, &candidates[i].precedence) {
            Some((Ordering::Greater, by)) => candidates[i].loses_by = Some(by),
            // What is weaker than the winner does not matter.
            _ => incomplete |= default_winner.is_none_or(|w| i <= w),
        }
    }
    // Neither do rules that cannot be read, if even so they are weaker.
    let winner = default_winner.map(|w| candidates[w].precedence);
    unread.retain(|i| {
        let d = &ir.decls[*i];
        let rule = ir.rule_of(d);
        let unknown = Precedence {
            important: d.important,
            layer: rule.layer,
            specificity: None,
            proximity: if rule.scopes.is_empty() {
                Proximity::Unscoped
            } else {
                Proximity::Unknown
            },
            order: d.order,
        };
        !winner.is_some_and(|w| matches!(compare(&w, &unknown), Some((Ordering::Greater, _))))
    });
    incomplete |= !unread.is_empty();
    if let Some(w) = default_winner {
        let winner = candidates[w].precedence;
        for i in (0..live).filter(|i| *i != w) {
            if compare(&winner, &candidates[i].precedence).is_none() {
                candidates[i].undecided = true;
                candidates[w].undecided |= candidates[i].applies == Applies::Always;
                incomplete = true;
            }
        }
    }
    Explanation {
        candidates,
        default_winner,
        incomplete,
        unread,
        left_out: left_out.len(),
    }
}

/// What the elements around the asked one say about the custom properties that
/// style queries ask for, as far as that is certain: a name, and a value if it
/// is one word, and whether there is a value at all.
pub fn queried_styles(ir: &Ir, page: &Page) -> Vec<(String, Option<String>, bool)> {
    let mut names = BTreeSet::new();
    if ir.registered {
        return Vec::new();
    }
    for rule in &ir.rules {
        for c in &rule.conditions {
            if !c.text.starts_with("@container") || !c.text.contains("style(") {
                continue;
            }
            let part = |c: char| !(c.is_alphanumeric() || "-_".contains(c));
            names.extend(c.text.split(part).filter(|n| n.starts_with("--")));
        }
    }
    let mut out = Vec::new();
    if names.is_empty() {
        return out;
    }
    let mut asked = page.clone();
    settle(&mut asked);
    let above: Vec<usize> = page.above(page.subject).collect();
    // Every step looks at all declarations.
    let mut left = 20_000_000 / ir.decls.len().max(1000);
    for name in names {
        for i in above.iter().copied() {
            let inline = |a: &(String, String)| a.0 == "style" && a.1.contains("--");
            let e = &page.nodes[i].element;
            if !e.exact || e.attrs.iter().any(inline) || left == 0 {
                break;
            }
            left -= 1;
            asked.subject = i;
            asked.nodes[i].element.closed = true;
            let found = explain_settled(ir, &asked, name);
            match (found.answer(), found.default_winner) {
                (Answer::Unset, _) if i == 0 && page.whole() => {
                    out.push((name.to_string(), None, false));
                    break;
                }
                // It is inherited.
                (Answer::Unset, _) => {}
                (Answer::Wins, Some(w)) => {
                    let value = &ir.decls[found.candidates[w].decl].value;
                    let word = |c: char| c.is_ascii_alphanumeric() || "-_.%#+".contains(c);
                    let lower = value.to_ascii_lowercase();
                    match lower.as_str() {
                        "inherit" | "unset" if i == 0 && page.whole() => {
                            out.push((name.to_string(), None, false));
                        }
                        "inherit" | "unset" => continue,
                        "initial" => out.push((name.to_string(), None, false)),
                        v if v.starts_with("revert") => {}
                        // Refers to something else, which can be missing.
                        v if v.contains(['(', '\\', '!']) => {}
                        v => {
                            let said = v.chars().all(word).then(|| value.clone());
                            out.push((name.to_string(), said, true));
                        }
                    }
                    break;
                }
                _ => break,
            }
        }
    }
    out
}

/// Among the selectors of one rule. An unknown distance could be the nearest.
fn strength(p: &Precedence) -> impl Ord + use<> {
    let near = match p.proximity {
        Proximity::Unscoped => 0,
        Proximity::Steps(n) => i64::from(u32::MAX - n),
        Proximity::Unknown => i64::MAX,
    };
    (p.specificity.map(|Specificity(a, b, c)| (a, b, c)), near)
}

/// Agrees with [`compare`] wherever that decides, and puts the rest in some
/// fixed order, which `compare` alone cannot do for sorting.
fn rank(p: &Precedence) -> impl Ord + use<> {
    let layer = match p.layer {
        Layer::Unordered(n) => (0, i64::from(n)),
        Layer::Ranked(n) => (1, i64::from(n)),
        Layer::Unlayered => (2, 0),
        // Also among those that are important.
        Layer::Attached => (3, 0),
    };
    let layer = if p.important && p.layer != Layer::Attached {
        (-layer.0, -layer.1)
    } else {
        layer
    };
    (p.important, layer, strength(p), p.order)
}

/// Is this selector about an element with some other class or ID?
fn elsewhere(s: &Complex, element: &Element, facts: &[Simple]) -> bool {
    let subject = s.rest.last().map_or(&s.first, |r| &r.1);
    let mut names = Vec::new();
    named(subject, &mut names);
    let given = |n: &Simple| match n {
        Simple::Class(c) => element.classes.contains(c),
        Simple::Id(i) => element.attrs.iter().any(|(n, v)| n == "id" && v == i),
        _ => false,
    };
    if names.iter().any(|n| given(n)) {
        return false;
    }
    let mut closed = facts.to_vec();
    closed.extend(
        names
            .into_iter()
            .map(|n| Simple::Not(vec![Complex::simple(vec![n.clone()])])),
    );
    intersect(s, &Complex::simple(closed)).result == Tri::No
}

/// Classes and IDs that a compound asks for, also as alternatives.
fn named<'a>(compound: &'a [Simple], out: &mut Vec<&'a Simple>) {
    for x in compound {
        match x {
            Simple::Class(_) | Simple::Id(_) => out.push(x),
            Simple::Is(l) | Simple::Where(l) => {
                for c in l {
                    named(c.rest.last().map_or(&c.first, |r| &r.1), out);
                }
            }
            _ => {}
        }
    }
}

/// The described element cannot fail to match.
fn always(s: &Complex, facts: &[Simple]) -> bool {
    if s.pseudo_element.is_some() {
        return false;
    }
    let mut c = facts.to_vec();
    c.push(Simple::Not(vec![s.clone()]));
    intersect(
        &Complex::simple(c),
        &Complex::simple(vec![Simple::Universal]),
    )
    .result
        == Tri::No
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{build, build_for};
    use ubis_syntax::{Environment, parse};

    #[test]
    fn ranks_and_classifies() {
        let css = ".b{color:red} .b:hover{color:blue} .b[data-t=x]{color:tan} \
                   @media print{.b{color:black}} .b{margin:0}";
        let ir = build(&[(css, &parse(css))]);
        let el = Element {
            classes: vec!["b".into()],
            absent: vec!["data-t".into()],
            ..Element::default()
        };
        let e = explain(&ir, &el, "color");
        let show: Vec<_> = e
            .candidates
            .iter()
            .map(|c| (ir.decls[c.decl].value.as_str(), c.applies))
            .collect();
        assert_eq!(
            show,
            [
                ("blue", Applies::Sometimes),
                ("black", Applies::Sometimes),
                ("red", Applies::Always),
                ("tan", Applies::Never),
            ]
        );
        assert_eq!(e.default_winner, Some(2));
        assert_eq!(e.candidates[1].loses_by, Some(Criterion::Specificity));
        assert!(!e.incomplete);
    }

    fn roles(css: &str, class: &str) -> (String, usize) {
        let ir = build(&[(css, &parse(css))]);
        let el = Element {
            classes: vec![class.into()],
            closed: true,
            ..Element::default()
        };
        let e = explain(&ir, &el, "color");
        let list: Vec<_> = e
            .candidates
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let value = &ir.decls[c.decl].value;
                match (c.undecided, c.applies) {
                    (true, _) => format!("{value}?"),
                    (_, Applies::Never) => format!("no {value}"),
                    _ if Some(i) == e.default_winner => format!("[{value}]"),
                    _ => value.clone(),
                }
            })
            .collect();
        (list.join(" "), e.left_out)
    }

    #[test]
    fn scopes_rank_between_specificity_and_order() {
        for (css, want) in [
            ("@scope (.x){.b{color:red}} .b{color:blue}", "red [blue]"),
            (".b{color:blue} @scope (.x){.b{color:red}}", "red [blue]"),
            ("@scope (.x){.b{color:red}} .b.b{color:blue}", "[blue] red"),
            // The root of the scope weighs nothing, unless written `:scope`.
            ("@scope (.x){& .b{color:red}} .b{color:blue}", "red [blue]"),
            ("@scope (.x){> .b{color:red}} .b{color:blue}", "red [blue]"),
            ("@scope (.x){& i{color:red}} .b{color:blue}", "[blue] red"),
            (
                "@scope (.x){:scope .b{color:red}} .b.b{color:blue}",
                "red [blue]",
            ),
            // Not relative to the rule around the scope.
            (
                ".x{@scope (&){.b{color:red}}} .b.b{color:blue}",
                "[blue] red",
            ),
            // Two scopes: distances decide, which are not known.
            (
                "@scope (.x){.b{color:red}} @scope (.y){.b{color:tan}} .b{color:blue}",
                "tan red [blue]",
            ),
        ] {
            assert_eq!(roles(css, "b").0, want, "{css}");
        }
        // A layer that is first named in a condition has no known place.
        let css = "@media print{@layer p{}} @layer q{.b{color:red}} @layer p{.b{color:blue}}";
        assert_eq!(roles(css, "b").0, "red? blue?");
    }

    #[test]
    fn values_that_some_browsers_do_not_take() {
        let css = ".a{width:1px;width:stretch;-webkit-line-clamp:2}";
        let ask = |property: &str, supports: &[&str]| {
            let mut given = Environment::default();
            supports.iter().for_each(|s| given.add_supports(s).unwrap());
            let ir = build_for(&[(css, &parse(css))], &given);
            let element = Element {
                classes: vec!["a".into()],
                ..Element::default()
            };
            let e = explain(&ir, &element, property);
            let roles: Vec<_> = (0..e.candidates.len())
                .map(|i| format!("{}: {}", ir.decls[e.candidates[i].decl].value, e.role(i)))
                .collect();
            (roles.join("; "), e.candidates[0].because())
        };
        let (roles, why) = ask("width", &[]);
        assert_eq!(roles, "stretch: wins when it applies; 1px: wins");
        assert!(why.contains("--supports \"width: stretch\""), "{why}");
        assert_eq!(
            ask("width", &["width: stretch"]).0,
            "stretch: wins; 1px: overridden"
        );
        assert_eq!(ask("width", &["all"]).0, "stretch: wins; 1px: overridden");
        assert_eq!(
            ask("width", &["not width: stretch"]).0,
            "1px: wins; stretch: cannot apply"
        );
        assert_eq!(ask("-webkit-line-clamp", &[]).0, "2: wins");
    }

    #[test]
    fn whole_elements_get_one_answer() {
        let answer = |css: &str, property: &str| {
            let ir = build(&[(css, &parse(css))]);
            let html = Element {
                tag: Some("html".into()),
                exact: true,
                ..Element::default()
            };
            let el = Element {
                tag: Some("p".into()),
                classes: vec!["b".into()],
                closed: true,
                exact: true,
                parents: vec![html],
                ..Element::default()
            };
            let e = explain(&ir, &el, property);
            let first = e.candidates.first();
            let value = first.map_or("", |c| ir.decls[c.decl].value.as_str());
            match e.answer() {
                Answer::Wins => format!("wins {value}"),
                a => a.as_str().to_string(),
            }
        };
        for (css, want) in [
            (".b{color:red}", "wins red"),
            ("", "unset"),
            (".b.on{color:red}", "unset"),
            (
                ".b{color:red} [hidden]{color:tan} i .b{color:tan}",
                "wins red",
            ),
            ("html>.b{color:red} .b{color:tan}", "wins red"),
            (".b:hover{color:red}", "depends"),
            (".b{color:red} .b:hover{color:tan}", "depends"),
            (".b{color:red} .b:disabled{color:tan}", "wins red"),
            // Browsers drop these; whether this one, depends on the browser.
            (".b{color:red} .b,{color:tan} .b,}{color:tan}", "wins red"),
            (".b, { .b & {color:tan} }", "unset"),
            (".b{color:red} .b, .c:new-thing{color:tan}", "depends"),
            // Not readable, but weaker, or not.
            (".b{color:red!important} [*|x]{color:tan}", "wins red"),
            (".b{color:red} [*|x]{color:tan}", "undecided"),
            // Weaker than the winner, in an unknown order.
            (
                "@media print{@layer p{}} @layer q{.b{color:tan}} @layer p{.b{color:tan}} .b{color:red}",
                "wins red",
            ),
        ] {
            assert_eq!(answer(css, "color"), want, "{css}");
        }
        for (css, want) in [
            (".b{margin-block:1px}", "unset"),
            (".b{margin-inline:1px}", "wins 1px"),
            (".b{margin-inline-start:1px}", "depends"),
            (".b{_margin-left:1px}", "unset"),
            (
                ".b{margin-block:1px} i{writing-mode:vertical-rl}",
                "depends",
            ),
            (
                ".b{margin-block:1px} i{writing-mode:horizontal-tb}",
                "unset",
            ),
        ] {
            assert_eq!(answer(css, "margin-left"), want, "{css}");
        }
    }

    #[test]
    fn rules_for_other_components_are_counted_only() {
        for (css, want) in [
            (".b{color:red} .sheet{color:blue}", ("[red]", 1)),
            (".b{color:red} #app{color:blue}", ("[red]", 1)),
            (".b{color:red} .b.on{color:blue}", ("blue [red]", 0)),
            (".b{color:red} .on .b{color:blue}", ("blue [red]", 0)),
            (".b{color:red} .b .on{color:blue}", ("[red]", 1)),
            (".b{color:red} :is(#x, .b){color:blue}", ("[blue] red", 0)),
            (".b{color:red} .on, .b{color:blue}", ("[blue] red", 0)),
            (
                ".b.on, .b{color:blue} .b{color:red}",
                ("blue [red] blue", 0),
            ),
            ("i{color:red} [hidden]{color:blue}", ("blue red", 0)),
            (":not(.on){color:red}", ("red", 0)),
            (".b:not(.b){color:red}", ("", 0)),
        ] {
            let got = roles(css, "b");
            assert_eq!((got.0.as_str(), got.1), want, "{css}");
        }
    }
}
