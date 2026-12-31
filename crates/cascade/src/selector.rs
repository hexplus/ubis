//! Selector model, specificity, and the intersection decision procedure.

use crate::Tri;
use std::collections::{BTreeMap, BTreeSet};

/// (ids, classes/attributes/pseudo-classes, types/pseudo-elements)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Specificity(pub u32, pub u32, pub u32);

impl std::ops::Add for Specificity {
    type Output = Specificity;
    fn add(self, o: Specificity) -> Specificity {
        Specificity(
            self.0.saturating_add(o.0),
            self.1.saturating_add(o.1),
            self.2.saturating_add(o.2),
        )
    }
}

impl std::fmt::Display for Specificity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({},{},{})", self.0, self.1, self.2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttrOp {
    /// `[a]`
    Exists,
    /// `[a="v"]`
    Equals,
    /// `[a~="v"]`
    Includes,
    /// `[a|="v"]`
    Dash,
    /// `[a^="v"]`
    Prefix,
    /// `[a$="v"]`
    Suffix,
    /// `[a*="v"]`
    Substring,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Simple {
    Universal,
    /// Lower-cased type selector.
    Type(String),
    Id(String),
    Class(String),
    Attr {
        /// Lower-cased attribute name.
        name: String,
        op: AttrOp,
        value: String,
        /// `Some(true)` for the `i` flag, `Some(false)` for `s`.
        ignore_case: Option<bool>,
    },
    /// Non-functional pseudo-class, lower-cased, without the colon.
    PseudoClass(String),
    Is(Vec<Complex>),
    Where(Vec<Complex>),
    Not(Vec<Complex>),
    /// Anything the model does not interpret. `None` specificity means that
    /// even the specificity is unknown.
    Opaque {
        text: String,
        specificity: Option<Specificity>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Combinator {
    Descendant,
    Child,
    /// `+`; preserved here, but not solved.
    Next,
    /// `~`; likewise.
    Later,
}

pub type Compound = Vec<Simple>;

/// A complex selector. `rest[i]` joins to the compound on its left.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Complex {
    pub first: Compound,
    pub rest: Vec<(Combinator, Compound)>,
    /// Pseudo-element with its colons and arguments, e.g. `::before`.
    pub pseudo_element: Option<String>,
}

impl Complex {
    pub fn simple(compound: Compound) -> Self {
        Complex {
            first: compound,
            rest: Vec::new(),
            pseudo_element: None,
        }
    }

    fn len(&self) -> usize {
        self.rest.len() + 1
    }

    fn compound(&self, i: usize) -> &Compound {
        if i == 0 {
            &self.first
        } else {
            &self.rest[i - 1].1
        }
    }

    /// The compound that matches the styled element itself.
    pub fn subject(&self) -> &Compound {
        self.compound(self.len() - 1)
    }

    /// `None` when any part has unknown specificity.
    pub fn specificity(&self) -> Option<Specificity> {
        let mut total = self.originating()?;
        if self.pseudo_element.is_some() {
            total = total + Specificity(0, 0, 1);
        }
        Some(total)
    }

    /// Without the pseudo-element.
    fn originating(&self) -> Option<Specificity> {
        let mut total = compound_specificity(&self.first)?;
        for (_, c) in &self.rest {
            total = total + compound_specificity(c)?;
        }
        Some(total)
    }
}

fn compound_specificity(c: &Compound) -> Option<Specificity> {
    let mut total = Specificity::default();
    for s in c {
        total = total
            + match s {
                Simple::Universal | Simple::Where(_) => Specificity::default(),
                Simple::Type(_) => Specificity(0, 0, 1),
                Simple::Id(_) => Specificity(1, 0, 0),
                Simple::Class(_) | Simple::Attr { .. } | Simple::PseudoClass(_) => {
                    Specificity(0, 1, 0)
                }
                Simple::Is(l) | Simple::Not(l) => list_specificity(l)?,
                Simple::Opaque { specificity, .. } => (*specificity)?,
            };
    }
    Some(total)
}

/// Highest specificity in a list, as `:is()` and `:not()` contribute.
///
/// In `&`, one for a pseudo-element matches nothing. Chromium leaves it out
/// here too, and Firefox and WebKit count what it is without the
/// pseudo-element.
pub fn list_specificity(list: &[Complex]) -> Option<Specificity> {
    let mut max = Specificity::default();
    let mut boxes = Specificity::default();
    for c in list {
        match &c.pseudo_element {
            None => max = max.max(c.specificity()?),
            Some(_) => boxes = boxes.max(c.originating()?),
        }
    }
    (boxes <= max).then_some(max)
}

// ---------------------------------------------------------------------------
// Intersection
// ---------------------------------------------------------------------------

/// An element that satisfies both selectors, when one can be described.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Witness {
    /// Outermost ancestor first; the last entry is the styled element.
    pub chain: Vec<WitnessElement>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WitnessElement {
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: BTreeSet<String>,
    pub attrs: BTreeMap<String, String>,
    /// Interaction state that must hold, e.g. `hover`.
    pub states: BTreeSet<String>,
}

impl std::fmt::Display for WitnessElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{}", self.tag.as_deref().unwrap_or("div"))?;
        if let Some(id) = &self.id {
            write!(f, " id=\"{id}\"")?;
        }
        if !self.classes.is_empty() {
            let c: Vec<_> = self.classes.iter().map(String::as_str).collect();
            write!(f, " class=\"{}\"", c.join(" "))?;
        }
        for (k, v) in &self.attrs {
            write!(f, " {k}=\"{v}\"")?;
        }
        write!(f, ">")?;
        for s in &self.states {
            write!(f, ":{s}")?;
        }
        Ok(())
    }
}

impl std::fmt::Display for Witness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, e) in self.chain.iter().enumerate() {
            if i > 0 {
                write!(f, " ")?;
            }
            write!(f, "{e}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intersection {
    pub result: Tri,
    /// Present only when `result` is [`Tri::Yes`].
    pub witness: Option<Witness>,
}

impl Intersection {
    fn no() -> Self {
        Intersection {
            result: Tri::No,
            witness: None,
        }
    }
    fn unknown() -> Self {
        Intersection {
            result: Tri::Unknown,
            witness: None,
        }
    }
}

/// Upper bound on conjunctions explored per query; beyond it: `Unknown`.
const MAX_CONJUNCTS: usize = 512;

/// A promise about the documents being styled: an element with one of the
/// `owners` classes has classes from at most one entry of `values`.
///
/// CSS does not enforce this. Answers that rely on it are only as good as the
/// markup, so nothing that rewrites CSS may use a contract.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exclusive {
    pub owners: BTreeSet<String>,
    /// For each value, the classes that select it.
    pub values: Vec<BTreeSet<String>>,
}

impl Exclusive {
    fn violated_by(&self, classes: &BTreeSet<String>) -> bool {
        !self.owners.is_disjoint(classes)
            && self
                .values
                .iter()
                .filter(|v| !v.is_disjoint(classes))
                .count()
                > 1
    }
}

/// Remaining work, and what may be assumed.
struct Search<'a> {
    budget: usize,
    contract: &'a [Exclusive],
}

/// Can one element be matched by both selectors at the same time?
pub fn intersect(a: &Complex, b: &Complex) -> Intersection {
    intersect_given(a, b, &[])
}

/// Like [`intersect`], for documents that keep the contract.
pub fn intersect_given(a: &Complex, b: &Complex, contract: &[Exclusive]) -> Intersection {
    if a.pseudo_element != b.pseudo_element {
        // Different boxes. Aliases (`:before`/`::before`) and functional
        // pseudo-elements are normalised or refused by the caller.
        return match (&a.pseudo_element, &b.pseudo_element) {
            (Some(x), Some(y))
                if [x, y]
                    .iter()
                    .any(|p| p.contains('(') || p.starts_with("::-")) =>
            {
                Intersection::unknown() // may alias, e.g. ::-moz-placeholder
            }
            _ => Intersection::no(),
        };
    }
    let mut search = Search {
        budget: MAX_CONJUNCTS,
        contract,
    };
    meet(a, Some(a.len() - 1), b, Some(b.len() - 1), &mut search)
}

/// Is there any element this selector can match?
pub fn satisfiable(a: &Complex) -> Tri {
    let any = Complex::simple(vec![Simple::Universal]);
    intersect(
        a,
        &Complex {
            pseudo_element: a.pseudo_element.clone(),
            ..any
        },
    )
    .result
}

/// One element must satisfy compound `i` of `a` and compound `j` of `b`
/// (`None`: that side places no demand on it), and its ancestors the rest.
fn meet(
    a: &Complex,
    i: Option<usize>,
    b: &Complex,
    j: Option<usize>,
    search: &mut Search,
) -> Intersection {
    if search.budget == 0 {
        return Intersection::unknown();
    }
    search.budget -= 1;

    let mut literals: Vec<&Simple> = Vec::new();
    if let Some(i) = i {
        literals.extend(a.compound(i));
    }
    if let Some(j) = j {
        literals.extend(b.compound(j));
    }
    let (here, element) = solve(&literals, search);
    if here == Tri::No {
        return Intersection::no();
    }

    let up = |c: &Complex, k: Option<usize>| match k {
        Some(k) if k > 0 => Some((c.rest[k - 1].0, k - 1)),
        _ => None,
    };
    let (ua, ub) = (up(a, i), up(b, j));
    let beside =
        |u: &Option<(Combinator, _)>| matches!(u, Some((Combinator::Next | Combinator::Later, _)));
    if beside(&ua) || beside(&ub) {
        return Intersection::unknown();
    }

    // Each option is one way of placing the next ancestors.
    let options: Vec<(Option<usize>, Option<usize>, Rest)> = match (ua, ub) {
        (None, None) => {
            return match (here, element) {
                (Tri::Yes, Some(e)) => Intersection {
                    result: Tri::Yes,
                    witness: Some(Witness { chain: vec![e] }),
                },
                _ => Intersection::unknown(),
            };
        }
        (Some((_, x)), None) => vec![(Some(x), None, Rest::None)],
        (None, Some((_, y))) => vec![(None, Some(y), Rest::None)],
        (Some((Combinator::Child, x)), Some((Combinator::Child, y))) => {
            vec![(Some(x), Some(y), Rest::None)]
        }
        // A descendant ancestor may sit above everything the other side
        // needs, so it only has to be satisfiable on its own. Sharing an
        // element can never succeed where that fails.
        (Some((Combinator::Descendant, x)), Some((_, y))) => vec![(None, Some(y), Rest::A(x))],
        (Some((_, x)), Some((Combinator::Descendant, y))) => vec![(Some(x), None, Rest::B(y))],
        _ => return Intersection::unknown(),
    };

    let mut best = Intersection::no();
    for (x, y, rest) in options {
        let near = meet(a, x, b, y, search);
        let far = match rest {
            Rest::None => None,
            Rest::A(k) => Some(meet(a, Some(k), b, None, search)),
            Rest::B(k) => Some(meet(a, None, b, Some(k), search)),
        };
        let far_result = far.as_ref().map_or(Tri::Yes, |f| f.result);
        let result = near.result.and(far_result).and(here);
        if result == Tri::Yes {
            let mut chain = far.and_then(|f| f.witness).map_or(Vec::new(), |w| w.chain);
            chain.extend(near.witness.map_or(Vec::new(), |w| w.chain));
            chain.extend(element.clone());
            return Intersection {
                result,
                witness: Some(Witness { chain }),
            };
        }
        best.result = best.result.or(result);
    }
    best
}

enum Rest {
    None,
    A(usize),
    B(usize),
}

#[derive(Clone, Debug)]
struct Literal {
    positive: bool,
    simple: Simple,
}

/// Decide whether one element can satisfy every simple selector given.
fn solve(simples: &[&Simple], search: &mut Search) -> (Tri, Option<WitnessElement>) {
    let mut conjuncts: Vec<Vec<Literal>> = vec![Vec::new()];
    for s in simples {
        let Some(alternatives) = expand(s, true, 0) else {
            // Too deep or too wide: treat the whole thing as an opaque test.
            let opaque = Literal {
                positive: true,
                simple: Simple::Opaque {
                    text: String::new(),
                    specificity: None,
                },
            };
            conjuncts.iter_mut().for_each(|c| c.push(opaque.clone()));
            continue;
        };
        if conjuncts.len().saturating_mul(alternatives.len().max(1)) > search.budget {
            return (Tri::Unknown, None);
        }
        conjuncts = conjuncts
            .iter()
            .flat_map(|c| {
                alternatives.iter().map(move |alt| {
                    let mut next = c.clone();
                    next.extend(alt.iter().cloned());
                    next
                })
            })
            .collect();
    }
    search.budget = search.budget.saturating_sub(conjuncts.len());

    let mut result = Tri::No;
    for c in &conjuncts {
        let (r, w) = solve_conjunct(c, search.contract);
        if r == Tri::Yes {
            return (r, w);
        }
        result = result.or(r);
    }
    (result, None)
}

/// Disjunctive normal form of one simple selector (or its negation).
/// `Some(vec![])` is "never"; `None` is "gave up".
fn expand(s: &Simple, positive: bool, depth: usize) -> Option<Vec<Vec<Literal>>> {
    if depth > 8 {
        return None;
    }
    let lit = || {
        vec![vec![Literal {
            positive,
            simple: s.clone(),
        }]]
    };
    match s {
        Simple::Is(list) | Simple::Where(list) => expand_list(s, list, positive, depth),
        Simple::Not(list) => expand_list(s, list, !positive, depth),
        Simple::Universal => Some(if positive {
            vec![Vec::new()]
        } else {
            Vec::new()
        }),
        _ => Some(lit()),
    }
}

fn expand_list(
    whole: &Simple,
    list: &[Complex],
    positive: bool,
    depth: usize,
) -> Option<Vec<Vec<Literal>>> {
    let opaque = || Literal {
        positive: true,
        simple: Simple::Opaque {
            text: format!("{whole:?}"),
            specificity: None,
        },
    };
    if positive {
        // Any member may match.
        let mut out = Vec::new();
        for c in list {
            if c.pseudo_element.is_some() {
                continue; // never matches inside :is()/:not()
            }
            let mut acc: Vec<Vec<Literal>> = vec![Vec::new()];
            for s in c.subject() {
                acc = product(&acc, &expand(s, true, depth + 1)?)?;
            }
            if !c.rest.is_empty() {
                // The subject is necessary; the ancestors are not modeled.
                acc.iter_mut().for_each(|a| a.push(opaque()));
            }
            out.extend(acc);
            if out.len() > MAX_CONJUNCTS {
                return None;
            }
        }
        Some(out)
    } else {
        // Every member must fail.
        let mut acc: Vec<Vec<Literal>> = vec![Vec::new()];
        for c in list {
            if c.pseudo_element.is_some() {
                continue;
            }
            let mut fails = Vec::new();
            for s in c.subject() {
                fails.extend(expand(s, false, depth + 1)?);
            }
            if !c.rest.is_empty() {
                fails.push(vec![opaque()]); // subject matches, ancestors do not
            }
            acc = product(&acc, &fails)?;
        }
        Some(acc)
    }
}

fn product(a: &[Vec<Literal>], b: &[Vec<Literal>]) -> Option<Vec<Vec<Literal>>> {
    if a.len().saturating_mul(b.len()) > MAX_CONJUNCTS {
        return None;
    }
    Some(
        a.iter()
            .flat_map(|x| b.iter().map(move |y| x.iter().chain(y).cloned().collect()))
            .collect(),
    )
}

/// States that can hold together on an ordinary element. Anything else is
/// `Unknown` when it would otherwise be reported as satisfiable.
const FREE_STATES: [&str; 5] = ["hover", "active", "focus", "focus-visible", "focus-within"];

/// Pairs that never hold on the same element.
pub const EXCLUSIVE: [(&str, &str); 5] = [
    ("enabled", "disabled"),
    ("link", "visited"),
    ("valid", "invalid"),
    ("required", "optional"),
    ("read-only", "read-write"),
];

#[derive(Default)]
struct AttrFacts<'a> {
    tests: Vec<(bool, AttrOp, &'a str, Option<bool>)>,
}

fn solve_conjunct(literals: &[Literal], contract: &[Exclusive]) -> (Tri, Option<WitnessElement>) {
    let mut e = WitnessElement::default();
    let mut unknown = false;
    let mut not_tags = BTreeSet::new();
    let mut not_ids = BTreeSet::new();
    let mut not_classes = BTreeSet::new();
    let mut not_states = BTreeSet::new();
    let mut attrs: BTreeMap<&str, AttrFacts> = BTreeMap::new();

    for l in literals {
        match (&l.simple, l.positive) {
            (Simple::Type(t), true) => match &e.tag {
                Some(old) if old != t => return (Tri::No, None),
                _ => e.tag = Some(t.clone()),
            },
            (Simple::Type(t), false) => {
                not_tags.insert(t.as_str());
            }
            (Simple::Id(v), true) => match &e.id {
                Some(old) if old != v => return (Tri::No, None),
                _ => e.id = Some(v.clone()),
            },
            (Simple::Id(v), false) => {
                not_ids.insert(v.as_str());
            }
            (Simple::Class(c), true) => {
                e.classes.insert(c.clone());
            }
            (Simple::Class(c), false) => {
                not_classes.insert(c.as_str());
            }
            (Simple::PseudoClass(p), true) => {
                e.states.insert(p.clone());
            }
            (Simple::PseudoClass(p), false) => {
                not_states.insert(p.as_str());
            }
            (
                Simple::Attr {
                    name,
                    op,
                    value,
                    ignore_case,
                },
                positive,
            ) => {
                if name == "id" || name == "class" {
                    unknown = true; // same data as #id/.class; not linked here
                } else {
                    attrs
                        .entry(name)
                        .or_default()
                        .tests
                        .push((positive, *op, value, *ignore_case));
                }
            }
            (Simple::Opaque { .. }, _) => unknown = true,
            (Simple::Universal, true) => {}
            (Simple::Universal, false) => return (Tri::No, None),
            (Simple::Is(_) | Simple::Where(_) | Simple::Not(_), _) => unknown = true,
        }
    }

    if e.tag.as_deref().is_some_and(|t| not_tags.contains(t))
        || e.id.as_deref().is_some_and(|i| not_ids.contains(i))
        || e.classes.iter().any(|c| not_classes.contains(c.as_str()))
        || e.states.iter().any(|s| not_states.contains(s.as_str()))
        || EXCLUSIVE
            .iter()
            .any(|(x, y)| e.states.contains(*x) && e.states.contains(*y))
        || contract.iter().any(|c| c.violated_by(&e.classes))
    {
        return (Tri::No, None);
    }

    for (name, facts) in &attrs {
        match solve_attr(name, facts) {
            AttrAnswer::Never => return (Tri::No, None),
            AttrAnswer::Unknown => unknown = true,
            AttrAnswer::Absent => {}
            AttrAnswer::Value(v) => {
                e.attrs.insert((*name).to_string(), v);
            }
        }
    }

    // A satisfiable answer must be something we can point at.
    if e.states.iter().any(|s| !FREE_STATES.contains(&s.as_str()))
        || not_states.iter().any(|s| !FREE_STATES.contains(s))
        || states_contradict(&e.states, &not_states)
        || matches!(e.tag.as_deref(), Some("html" | "head" | "body"))
    {
        unknown = true;
    }
    if e.tag.is_none() && not_tags.contains("div") {
        e.tag = Some("x-other".into());
    }
    if unknown {
        (Tri::Unknown, None)
    } else {
        (Tri::Yes, Some(e))
    }
}

/// `:focus-visible` implies `:focus`, which implies `:focus-within`. The
/// combination is really unsatisfiable, but we only claim `Unknown`.
fn states_contradict(yes: &BTreeSet<String>, no: &BTreeSet<&str>) -> bool {
    (yes.contains("focus-visible") && (no.contains("focus") || no.contains("focus-within")))
        || (yes.contains("focus") && no.contains("focus-within"))
}

enum AttrAnswer {
    Never,
    Unknown,
    Absent,
    Value(String),
}

fn solve_attr(name: &str, facts: &AttrFacts) -> AttrAnswer {
    // HTML matches the values of some attributes (e.g. `type`) without regard
    // to case; `data-*` and `aria-*` are always case-sensitive by default.
    let case_known = name.starts_with("data-") || name.starts_with("aria-");
    let test = |v: &str, op: AttrOp, w: &str, ic: Option<bool>| -> Tri {
        let exact = attr_matches(v, op, w);
        let folded = attr_matches(&v.to_ascii_lowercase(), op, &w.to_ascii_lowercase());
        let r = match ic {
            Some(true) => folded,
            Some(false) => exact,
            None if case_known || exact == folded => exact,
            None => return Tri::Unknown,
        };
        if r { Tri::Yes } else { Tri::No }
    };

    let present = facts.tests.iter().any(|t| t.0);
    if !present {
        // Every test is negated: leaving the attribute off satisfies them.
        return AttrAnswer::Absent;
    }
    if facts
        .tests
        .iter()
        .any(|(pos, op, ..)| !pos && *op == AttrOp::Exists)
    {
        return AttrAnswer::Never;
    }

    let check = |v: &str| -> Tri {
        facts.tests.iter().fold(Tri::Yes, |acc, (pos, op, w, ic)| {
            let r = test(v, *op, w, *ic);
            acc.and(match (pos, r) {
                (true, r) => r,
                (false, Tri::Yes) => Tri::No,
                (false, Tri::No) => Tri::Yes,
                (false, Tri::Unknown) => Tri::Unknown,
            })
        })
    };

    // A positive equality pins the value, so the check is complete.
    if let Some((_, _, v, ic)) = facts
        .tests
        .iter()
        .find(|(pos, op, ..)| *pos && *op == AttrOp::Equals)
    {
        return match check(v) {
            Tri::Yes => AttrAnswer::Value((*v).to_string()),
            // Another casing might still satisfy the rest.
            Tri::No if *ic == Some(true) => AttrAnswer::Unknown,
            Tri::No => AttrAnswer::Never,
            Tri::Unknown => AttrAnswer::Unknown,
        };
    }

    // Otherwise try a few constructions; failing to find one proves nothing.
    let pick = |ops: &[AttrOp]| {
        facts
            .tests
            .iter()
            .filter(|t| t.0 && ops.contains(&t.1))
            .map(|t| t.2)
            .collect::<Vec<_>>()
    };
    let prefix = pick(&[AttrOp::Prefix, AttrOp::Dash]).concat();
    let middle = pick(&[AttrOp::Substring]).concat();
    let suffix = pick(&[AttrOp::Suffix]).concat();
    let words = pick(&[AttrOp::Includes]).join(" ");
    for v in [
        String::new(),
        "x".to_string(),
        prefix.clone(),
        suffix.clone(),
        words.clone(),
        format!("{prefix}{middle}{suffix}"),
        format!("{prefix} {words} {middle}{suffix}"),
    ] {
        if check(&v) == Tri::Yes {
            return AttrAnswer::Value(v);
        }
    }
    AttrAnswer::Unknown
}

/// Compares case-sensitively.
pub fn attr_matches(v: &str, op: AttrOp, w: &str) -> bool {
    match op {
        AttrOp::Exists => true,
        AttrOp::Equals => v == w,
        AttrOp::Includes => {
            !w.is_empty()
                && !w.contains(|c: char| c.is_ascii_whitespace())
                && v.split_ascii_whitespace().any(|x| x == w)
        }
        AttrOp::Dash => v == w || (v.starts_with(w) && v[w.len()..].starts_with('-')),
        AttrOp::Prefix => !w.is_empty() && v.starts_with(w),
        AttrOp::Suffix => !w.is_empty() && v.ends_with(w),
        AttrOp::Substring => !w.is_empty() && v.contains(w),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(c: &str) -> Simple {
        Simple::Class(c.into())
    }
    fn eq(n: &str, v: &str) -> Simple {
        Simple::Attr {
            name: n.into(),
            op: AttrOp::Equals,
            value: v.into(),
            ignore_case: None,
        }
    }
    fn one(s: Vec<Simple>) -> Complex {
        Complex::simple(s)
    }
    fn chain(first: Vec<Simple>, rest: Vec<(Combinator, Vec<Simple>)>) -> Complex {
        Complex {
            first,
            rest,
            pseudo_element: None,
        }
    }

    #[test]
    fn independent_classes_can_meet() {
        let r = intersect(&one(vec![class("a")]), &one(vec![class("b")]));
        assert_eq!(r.result, Tri::Yes);
        assert_eq!(r.witness.unwrap().to_string(), "<div class=\"a b\">");
    }

    #[test]
    fn different_values_of_one_attribute_are_disjoint() {
        let r = intersect(&one(vec![eq("data-x", "1")]), &one(vec![eq("data-x", "2")]));
        assert_eq!(r.result, Tri::No);
    }

    #[test]
    fn html_case_insensitive_attributes_are_not_called_disjoint() {
        let r = intersect(
            &one(vec![eq("type", "text")]),
            &one(vec![eq("type", "TEXT")]),
        );
        assert_eq!(r.result, Tri::Unknown);
        let r = intersect(
            &one(vec![eq("data-x", "text")]),
            &one(vec![eq("data-x", "TEXT")]),
        );
        assert_eq!(r.result, Tri::No);
    }

    #[test]
    fn default_variant_encoding_partitions_the_axis() {
        let not = |vs: &[&str]| {
            Simple::Where(vec![one(vec![Simple::Not(
                vs.iter()
                    .map(|v| one(vec![eq("data-ubis-tone", v)]))
                    .collect(),
            )])])
        };
        let default = one(vec![class("b"), not(&["secondary", "danger"])]);
        let danger = one(vec![
            class("b"),
            Simple::Where(vec![one(vec![eq("data-ubis-tone", "danger")])]),
        ]);
        assert_eq!(intersect(&default, &danger).result, Tri::No);
        assert_eq!(satisfiable(&default), Tri::Yes);
        assert_eq!(default.specificity(), Some(Specificity(0, 1, 0)));
    }

    #[test]
    fn a_contract_makes_modifiers_exclusive_for_its_owner_only() {
        let set = |c: &[&str]| c.iter().map(|c| c.to_string()).collect::<BTreeSet<_>>();
        let contract = [Exclusive {
            owners: set(&["button"]),
            values: vec![set(&["danger", "tone:danger"]), set(&["primary"])],
        }];
        let ask = |a: &[&str], b: &[&str]| {
            let c = |l: &[&str]| one(l.iter().map(|c| class(c)).collect());
            intersect_given(&c(a), &c(b), &contract).result
        };
        assert_eq!(ask(&["button", "danger"], &["button", "primary"]), Tri::No);
        assert_eq!(ask(&["button", "tone:danger"], &["primary"]), Tri::No);
        assert_eq!(ask(&["button", "danger"], &["tone:danger"]), Tri::Yes);
        assert_eq!(ask(&["danger"], &["primary"]), Tri::Yes);
    }

    #[test]
    fn hover_and_focus_can_hold_together() {
        let p = |s: &str| one(vec![class("a"), Simple::PseudoClass(s.into())]);
        assert_eq!(intersect(&p("hover"), &p("focus")).result, Tri::Yes);
        assert_eq!(intersect(&p("enabled"), &p("disabled")).result, Tri::No);
        assert_eq!(intersect(&p("checked"), &p("hover")).result, Tri::Unknown);
    }

    #[test]
    fn child_chains_are_checked_at_the_parent() {
        let c = |p: Simple| chain(vec![p], vec![(Combinator::Child, vec![class("x")])]);
        assert_eq!(
            intersect(&c(Simple::Id("p".into())), &c(Simple::Id("q".into()))).result,
            Tri::No
        );
        let d = chain(
            vec![Simple::Id("q".into())],
            vec![(Combinator::Descendant, vec![class("x")])],
        );
        assert_eq!(intersect(&c(Simple::Id("p".into())), &d).result, Tri::Yes);
    }

    #[test]
    fn siblings_and_opaque_parts_stay_unknown() {
        let s = chain(vec![class("a")], vec![(Combinator::Next, vec![class("x")])]);
        assert_eq!(intersect(&s, &one(vec![class("x")])).result, Tri::Unknown);
        let o = one(vec![Simple::Opaque {
            text: ":has(a)".into(),
            specificity: None,
        }]);
        assert_eq!(intersect(&o, &one(vec![class("x")])).result, Tri::Unknown);
        assert_eq!(o.specificity(), None);
    }

    #[test]
    fn opaque_parts_do_not_hide_a_real_contradiction() {
        let o = one(vec![
            Simple::Opaque {
                text: ":has(a)".into(),
                specificity: None,
            },
            Simple::Id("p".into()),
        ]);
        assert_eq!(
            intersect(&o, &one(vec![Simple::Id("q".into())])).result,
            Tri::No
        );
    }

    #[test]
    fn pseudo_elements_are_separate_boxes() {
        let mut before = one(vec![class("a")]);
        before.pseudo_element = Some("::before".into());
        assert_eq!(intersect(&before, &one(vec![class("a")])).result, Tri::No);
    }

    #[test]
    fn exponential_input_is_bounded() {
        let pair = Simple::Is(vec![one(vec![class("p")]), one(vec![class("q")])]);
        let big = one(vec![pair; 40]);
        assert_eq!(intersect(&big, &big).result, Tri::Unknown);
    }
}
