//! Does a selector match one described element? Yes, no, or unknown.
//!
//! The kernel's `intersect` asks whether *some* element fits a description.
//! Here the element may be known completely, and those around it too.

use crate::explain::Element;
use crate::ir::Scope;
use crate::page::Page;
use crate::states::{decided, language, language_name, right_to_left};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use ubis_cascade::Tri;
use ubis_cascade::precedence::Proximity;
use ubis_cascade::selector::{AttrOp, Combinator, Complex, EXCLUSIVE, Simple, attr_matches};
use ubis_syntax::selector::{HAS_ANCHOR, SCOPE_ROOT, Structural, structural};

/// Elements that can be in a state at all. Browsers agree on these, except on
/// `:optional`, which is left out; `tests/browser/explain.test.mjs` compares.
const ONLY: [(&str, &[&str]); 8] = [
    ("disabled", CONTROLS),
    ("enabled", CONTROLS),
    ("checked", &["input", "option"]),
    ("link", &["a", "area"]),
    ("visited", &["a", "area"]),
    ("any-link", &["a", "area"]),
    ("required", &["input", "select", "textarea"]),
    ("placeholder-shown", &["input", "textarea"]),
];
const CONTROLS: &[&str] = &[
    "button", "fieldset", "input", "optgroup", "option", "select", "textarea",
];

/// Names that every browser knows. One it does not know makes the whole rule
/// invalid there, whatever else is in the selector list.
const PSEUDOS: &str = " hover active focus focus-visible focus-within link visited any-link target \
    root empty first-child last-child only-child first-of-type last-of-type only-of-type enabled \
    disabled checked indeterminate default required optional valid invalid in-range out-of-range \
    read-only read-write placeholder-shown autofill defined modal user-valid user-invalid scope \
    is where not has nth-child nth-last-child nth-of-type nth-last-of-type lang dir host \
    before after first-line first-letter marker selection placeholder backdrop \
    file-selector-button part slotted cue state fullscreen popover-open ";

/// Those of [`PSEUDOS`] with two colons.
const ELEMENTS: &str = " before after first-line first-letter marker selection placeholder \
    backdrop file-selector-button part slotted cue ";

/// Those of [`PSEUDOS`] that need something in parentheses.
const FUNCTIONS: &str = " is where not has nth-child nth-last-child nth-of-type \
    nth-last-of-type lang dir state ";

/// States that some browsers know. The rule can still be dropped by the others.
const NEWER: &str = " open playing paused muted seeking stalled buffering volume-locked \
    picture-in-picture current past future target-current active-view-transition heading \
    has-slotted interest-source -webkit-autofill -webkit-any-link -webkit-full-screen \
    -moz-focusring -moz-ui-invalid ";

/// In [`PSEUDOS`], but nothing that an element is or is not by itself.
const NOT_STATES: &str = " root scope is where not has nth-child nth-last-child nth-of-type \
    nth-last-of-type lang dir host before after first-line first-letter marker selection \
    placeholder backdrop file-selector-button part slotted cue state ";

/// States that change with the mouse and the keyboard.
const INTERACTION: [&str; 5] = ["hover", "active", "focus", "focus-visible", "focus-within"];

/// Those that hold for all parents of an element, too.
const AROUND: [&str; 3] = ["hover", "active", "focus-within"];

/// Whatever is in the first state is in the second.
const IMPLIES: [(&str, &str); 13] = [
    ("focus-visible", "focus"),
    ("focus", "focus-within"),
    ("link", "any-link"),
    ("visited", "any-link"),
    ("user-valid", "valid"),
    ("user-invalid", "invalid"),
    ("only-child", "first-child"),
    ("only-child", "last-child"),
    ("only-child", "only-of-type"),
    ("first-child", "first-of-type"),
    ("last-child", "last-of-type"),
    ("only-of-type", "first-of-type"),
    ("only-of-type", "last-of-type"),
];

/// Pseudo-classes and pseudo-elements, with their colons, that are not known to
/// be in every browser.
pub fn unknown_pseudos(s: &Complex, out: &mut Vec<String>) {
    doubts(s, out);
}

/// Can `explain` be told that an element is in this state?
pub fn is_state(name: &str) -> bool {
    let word = format!(" {name} ");
    let custom = name
        .strip_prefix("state(")
        .and_then(|n| n.strip_suffix(')'));
    (PSEUDOS.contains(&word) && !NOT_STATES.contains(&word))
        || NEWER.contains(&word)
        || custom.is_some_and(|n| {
            !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || "-_".contains(c))
        })
}

/// Add everything to the states of all elements that follows from those that are
/// there already.
pub fn settle(page: &mut Page) {
    let quiet = page.nodes[page.subject].element.quiet;
    // From the inside out: whoever is over an element is over its parents.
    for i in (0..page.nodes.len()).rev() {
        let children = page.nodes[i].children.clone();
        let inside = |name: &str| {
            let mut c = children.iter();
            c.any(|c| has(&page.nodes[*c].element.states, name, true))
        };
        let inherited = AROUND.map(|n| (n, inside(n)));
        let e = &mut page.nodes[i].element.states;
        for (name, _) in inherited.iter().filter(|n| n.1) {
            add(e, name, true);
        }
        // One element has the focus, and here it is further inside.
        if inherited.contains(&("focus-within", true)) {
            add(e, "focus", false);
        }
        // What is stated comes first and is never replaced.
        while IMPLIES.iter().any(|(a, b)| {
            (has(e, a, true) && add(e, b, true)) || (has(e, b, false) && add(e, a, false))
        }) {}
        for (a, b) in EXCLUSIVE {
            for (a, b) in [(a, b), (b, a)] {
                if has(e, a, true) {
                    add(e, b, false);
                }
            }
        }
    }
    if !quiet {
        return;
    }
    let mut line: BTreeSet<usize> = page.above(page.subject).collect();
    line.insert(page.subject);
    // Over a label is also over what it is for, wherever that is.
    let label = page.nodes.iter().any(|n| {
        let on = |s| has(&n.element.states, s, true);
        n.tag() == Some("label") && (on("hover") || on("active"))
    });
    for i in 0..page.nodes.len() {
        // The mouse and the focus may be in here, if they are in the parent and
        // not known to be anywhere else in it.
        let near = |name: &str| {
            let Some(p) = page.nodes[i].parent.filter(|_| !line.contains(&i)) else {
                return false;
            };
            let p = &page.nodes[p];
            let there = |c: &usize| has(&page.nodes[*c].element.states, name, true);
            !has(&p.element.states, name, false)
                && !(name == "focus-within" && has(&p.element.states, "focus", true))
                && !p.children.iter().any(there)
        };
        let [hover, active, within] = AROUND.map(|n| near(n) || (label && n != "focus-within"));
        let e = &page.nodes[i].element.states;
        // Pressing usually hovers, and focus may be visible or not.
        let focus = !has(e, "focus", false) && (within || has(e, "focus-within", true));
        let open = |name: &str| match name {
            "hover" => hover || has(e, "active", true),
            "active" => active,
            "focus-within" => within,
            _ => focus,
        };
        let closed: Vec<&str> = INTERACTION.into_iter().filter(|n| !open(n)).collect();
        for name in closed {
            add(&mut page.nodes[i].element.states, name, false);
        }
    }
}

fn has(states: &[(String, bool)], name: &str, on: bool) -> bool {
    states.iter().any(|s| s.0 == name && s.1 == on)
}

/// Unless it is there already; says whether it was added.
fn add(states: &mut Vec<(String, bool)>, name: &str, on: bool) -> bool {
    let new = !states.iter().any(|s| s.0 == name);
    if new {
        states.push((name.to_string(), on));
    }
    new
}

/// Is this selector certainly valid in every browser?
pub fn valid(s: &Complex) -> bool {
    let mut parts = Vec::new();
    doubts(s, &mut parts) && parts.is_empty()
}

/// Is this selector valid in the browser that is described? `known` are parts
/// that it knows or not, and `modern` says that it knows all others.
pub fn valid_in(s: &Complex, known: &[(String, bool)], modern: bool) -> Tri {
    let mut parts = Vec::new();
    let rest = if doubts(s, &mut parts) {
        Tri::Yes
    } else {
        Tri::Unknown
    };
    let knows = |part: &String| match known.iter().rfind(|k| k.0 == *part) {
        Some((_, true)) => Tri::Yes,
        // `:is()` and `:where()` forgive, and the rule stays.
        Some((_, false)) if forgiven(s, part) => Tri::Unknown,
        Some((_, false)) => Tri::No,
        None if modern => Tri::Yes,
        None => Tri::Unknown,
    };
    parts.iter().fold(rest, |r, p| r.and(knows(p)))
}

/// Is this part perhaps only inside a list that forgives?
fn forgiven(s: &Complex, part: &str) -> bool {
    let mut parts = Vec::new();
    doubts(&outer(s), &mut parts);
    !parts.iter().any(|p| p == part)
}

/// Without the lists that forgive.
fn outer(s: &Complex) -> Complex {
    let compound = |c: &[Simple]| {
        let left = c.iter().filter_map(|x| match x {
            Simple::Is(_) | Simple::Where(_) => None,
            Simple::Not(l) => Some(Simple::Not(l.iter().map(outer).collect())),
            x => Some(x.clone()),
        });
        left.collect()
    };
    Complex {
        first: compound(&s.first),
        rest: s.rest.iter().map(|r| (r.0, compound(&r.1))).collect(),
        pseudo_element: s.pseudo_element.clone(),
    }
}

/// Collect what some browser may not know, such as `:open`, as it is written in
/// lower case. False if something else is in doubt.
pub fn doubts(s: &Complex, out: &mut Vec<String>) -> bool {
    let known = |text: &str| {
        let name = text.split('(').next().unwrap_or(text);
        PSEUDOS.contains(&format!(" {name} ")) && !ELEMENTS.contains(&format!(" {name} "))
    };
    if let Some(p) = &s.pseudo_element {
        let text = p.trim_start_matches(':');
        let name = text.split('(').next().unwrap_or(text);
        if !ELEMENTS.contains(&format!(" {name} ")) {
            out.push(p.to_ascii_lowercase());
        }
    }
    let mut sure = s.pseudo_element.as_deref().is_none_or(plain_element);
    for x in parts(s) {
        match x {
            Simple::Attr {
                ignore_case: Some(false),
                ..
            } => sure = false,
            // A state of a pseudo-element.
            Simple::Opaque { text, .. }
                if text.starts_with(':') && text != SCOPE_ROOT && text != HAS_ANCHOR =>
            {
                let part = s.pseudo_element.as_deref().unwrap_or_default();
                let stateful = part == "::file-selector-button" || part.starts_with("::part(");
                sure &= stateful && matches!(text.as_str(), ":hover" | ":active" | ":focus");
                if !known(&text[1..]) {
                    out.push(text.to_ascii_lowercase());
                }
            }
            Simple::PseudoClass(p) if !known(p) => out.push(format!(":{p}")),
            // These need something in parentheses.
            Simple::PseudoClass(p) => sure &= !FUNCTIONS.contains(&format!(" {p} ")),
            Simple::Opaque { text, .. } => match text.strip_suffix('|') {
                Some(prefix) => sure &= matches!(prefix, "" | "*"),
                None if text == SCOPE_ROOT || text == HAS_ANCHOR => {}
                None if [
                    "has(",
                    "nth-child(",
                    "nth-last-child(",
                    "nth-of-type(",
                    "nth-last-of-type(",
                ]
                .iter()
                .any(|n| text.starts_with(n)) =>
                {
                    match structural(text) {
                        Some(Structural::Has(l)) => {
                            for c in &l {
                                let nested = |x: &Simple| matches!(x, Simple::Opaque { text, .. } if text.starts_with("has("));
                                sure &= c.pseudo_element.is_none()
                                    && !parts(c).any(nested)
                                    && doubts(c, out);
                            }
                        }
                        Some(Structural::Nth { of, .. }) => {
                            for c in of.iter().flatten() {
                                sure &= c.pseudo_element.is_none() && doubts(c, out);
                            }
                        }
                        None => sure = false,
                    }
                }
                None if text == "&" => sure = false,
                None => {
                    if !known(text) {
                        out.push(format!(":{}", text.to_ascii_lowercase()));
                    }
                    sure &= plain_function(text);
                }
            },
            Simple::Is(l) | Simple::Where(l) | Simple::Not(l) => {
                for c in l {
                    sure &= doubts(c, out);
                }
            }
            _ => {}
        }
    }
    sure
}

/// Is this pseudo-element written as every browser takes it?
fn plain_element(p: &str) -> bool {
    let text = p.trim_start_matches(':');
    let Some((name, rest)) = text.split_once('(') else {
        return !matches!(text, "part" | "slotted" | "highlight");
    };
    let argument = rest.trim_end_matches(')').trim();
    let ident = |t: &str| {
        t.starts_with(|c: char| c.is_ascii_alphabetic())
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    match name {
        "part" => !argument.is_empty() && argument.split_ascii_whitespace().all(ident),
        "slotted" => argument == "*" || ident(argument.trim_start_matches('.')),
        _ => false,
    }
}

/// Is this pseudo-class with an argument written as every browser takes it?
fn plain_function(text: &str) -> bool {
    let Some((name, rest)) = text.split_once('(') else {
        return true;
    };
    let argument = rest.trim_end_matches(')').trim();
    match name.to_ascii_lowercase().as_str() {
        "lang" => language_name(argument).is_some(),
        "dir" => matches!(argument, "ltr" | "rtl"),
        "state" => language_name(argument).is_some(),
        "host" => !argument.contains([' ', ',', ':', '>']) && !argument.is_empty(),
        _ => false,
    }
}

fn parts(s: &Complex) -> impl Iterator<Item = &Simple> {
    let rest = s.rest.iter().map(|r| &r.1);
    std::iter::once(&s.first).chain(rest).flatten()
}

/// Upper bound on compounds compared per question; beyond it: unknown.
const MAX_WORK: usize = 1 << 16;

/// Everything a selector is compared with, apart from the element.
#[derive(Clone, Copy)]
struct Ask<'a> {
    page: &'a Page,
    depth: usize,
    work: &'a Cell<usize>,
    /// The root of the scope.
    scope: Option<usize>,
    /// The element whose `:has()` is being decided.
    anchor: Option<usize>,
}

impl Ask<'_> {
    /// Count some work; says whether there was enough left.
    fn spend(&self, work: usize) -> bool {
        let left = self.work.get().checked_sub(work);
        self.work.set(left.unwrap_or(0));
        left.is_some()
    }
}

/// The element itself, not one of its pseudo-elements.
pub fn matches(s: &Complex, page: &Page, node: usize) -> Tri {
    let work = Cell::new(MAX_WORK);
    let ask = Ask {
        page,
        depth: 0,
        work: &work,
        scope: None,
        anchor: None,
    };
    complex(s, node, ask)
}

/// Like [`matches`], for the asked element and a selector in `@scope`, and how
/// near the root is. The scopes are given from the outside in; a root of an
/// inner one is itself in the scope of an outer one.
pub fn matches_in(s: &Complex, scopes: &[&Scope], page: &Page) -> (Tri, Proximity) {
    if s.pseudo_element.is_some() {
        return (Tri::No, Proximity::Unknown);
    }
    // From the inside out.
    let line: Vec<usize> = std::iter::once(page.subject)
        .chain(page.above(page.subject))
        .collect();
    let work = Cell::new(MAX_WORK);
    let outside = Ask {
        page,
        depth: 0,
        work: &work,
        scope: None,
        anchor: None,
    };
    let within = |root: usize| Ask {
        scope: Some(root),
        ..outside
    };
    let any = |l: &[Complex], node: usize, ask: Ask| {
        l.iter().fold(Tri::No, |r, c| r.or(complex(c, node, ask)))
    };
    let unknown_if = |t: Tri| t.and(Tri::Unknown);
    // Which of them are roots, with the element in their scope?
    let mut roots: Vec<Tri> = Vec::new();
    for (level, scope) in scopes.iter().enumerate() {
        roots = (0..line.len())
            .map(|i| {
                let mut is_root = if level == 0 {
                    any(&scope.root, line[i], outside)
                } else {
                    let of = |k: usize| roots[k].and(any(&scope.root, line[i], within(line[k])));
                    (i..line.len()).fold(Tri::No, |r, k| r.or(of(k)))
                };
                if level > 0 && !page.whole() {
                    is_root = is_root.or(unknown_if(any(&scope.root, line[i], outside)));
                }
                if is_root == Tri::No {
                    return Tri::No;
                }
                // The root itself is never a limit.
                let limit = |r: Tri, k: usize| r.or(any(&scope.limit, line[k], within(line[i])));
                is_root.and(not((0..i).fold(Tri::No, limit)))
            })
            .collect();
    }
    // In the scope, and does the selector match?
    let roots: Vec<(Tri, Tri)> = roots
        .into_iter()
        .zip(&line)
        .map(|(is_root, root)| match is_root {
            Tri::No => (Tri::No, Tri::No),
            r => (r, complex(s, page.subject, within(*root))),
        })
        .collect();
    let mut result = roots.iter().fold(Tri::No, |r, x| r.or(x.0.and(x.1)));
    let above = !page.whole() && complex(s, page.subject, outside) != Tri::No;
    if above {
        result = result.or(Tri::Unknown);
    }
    // The nearest root counts for which the selector matches.
    let mut open = (0..line.len()).filter(|i| roots[*i].0.and(roots[*i].1) != Tri::No);
    let proximity = match open.next() {
        Some(i)
            if roots[i] == (Tri::Yes, Tri::Yes)
                // The same for every root above, so it is this one or none.
                || (roots[i].0 == Tri::Yes && anywhere_below(s))
                || (open.next().is_none() && !above) =>
        {
            Proximity::Steps(i as u32)
        }
        _ => Proximity::Unknown,
    };
    (result, proximity)
}

/// Does this selector only say that the element is somewhere below the root,
/// and what it is itself, as `.title:hover` in `@scope`?
fn anywhere_below(s: &Complex) -> bool {
    let root = |x: &Simple| matches!(x, Simple::Opaque { text, .. } if text == SCOPE_ROOT);
    let is_root = |x: &Simple| match x {
        Simple::Is(l) => l
            .iter()
            .all(|c| c.rest.is_empty() && c.first.iter().all(root)),
        _ => false,
    };
    fn plain(x: &Simple) -> bool {
        match x {
            Simple::Opaque { .. } => false,
            Simple::PseudoClass(p) => p != "scope",
            Simple::Is(l) | Simple::Where(l) | Simple::Not(l) => l
                .iter()
                .all(|c| c.rest.is_empty() && c.first.iter().all(plain)),
            _ => true,
        }
    }
    s.first.iter().all(is_root)
        && matches!(&s.rest[..], [(Combinator::Descendant, own)] if own.iter().all(plain))
}

fn not(t: Tri) -> Tri {
    match t {
        Tri::Yes => Tri::No,
        Tri::No => Tri::Yes,
        Tri::Unknown => Tri::Unknown,
    }
}

fn complex(s: &Complex, node: usize, ask: Ask) -> Tri {
    if s.pseudo_element.is_some() {
        return Tri::No; // never matches inside `:is()`
    }
    if ask.depth > 8 {
        return Tri::Unknown;
    }
    let page = ask.page;
    let Some(((_, own), left)) = s.rest.split_last() else {
        return compound(&s.first, node, ask);
    };
    let own = compound(own, node, ask);
    if own == Tri::No {
        return Tri::No;
    }
    // Which elements matter for each part, from the last to the first?
    let mut places: Vec<BTreeSet<usize>> = vec![BTreeSet::from([node])];
    for (combinator, _) in s.rest.iter().rev() {
        let mut next = BTreeSet::new();
        for x in &places[places.len() - 1] {
            match combinator {
                Combinator::Child => next.extend(page.nodes[*x].parent),
                Combinator::Descendant => {
                    let new = page.above(*x).take_while(|p| !next.contains(p));
                    let new: Vec<usize> = new.collect();
                    next.extend(new);
                }
                Combinator::Next => next.extend(before(page, *x).last()),
                Combinator::Later => {
                    let new = before(page, *x).iter().rev();
                    let new: Vec<usize> = new.take_while(|p| !next.contains(p)).copied().collect();
                    next.extend(new);
                }
            }
        }
        if !ask.spend(next.len() + 1) {
            return Tri::Unknown;
        }
        places.push(next);
    }
    places.reverse();
    // Does the selector up to here match, with its last part at that element?
    let mut at: BTreeMap<usize, Tri> = places[0]
        .iter()
        .map(|x| (*x, compound(&s.first, *x, ask)))
        .collect();
    let outside = if page.whole() { Tri::No } else { Tri::Unknown };
    let relate = |at: &BTreeMap<usize, Tri>, combinator: Combinator, x: usize| {
        let get = |x: &usize| at.get(x).copied().unwrap_or(Tri::Unknown);
        let beside = match page.row(x).1 {
            true => Tri::No,
            false => Tri::Unknown,
        };
        match combinator {
            Combinator::Child => page.nodes[x].parent.map_or(outside, |p| get(&p)),
            Combinator::Descendant => page.above(x).fold(outside, |a, b| a.or(get(&b))),
            Combinator::Next if beside == Tri::Unknown => Tri::Unknown,
            Combinator::Next => before(page, x).last().map_or(Tri::No, get),
            Combinator::Later => before(page, x).iter().fold(beside, |a, b| a.or(get(b))),
        }
    };
    for ((combinator, part), places) in left.iter().zip(&places[1..]) {
        at = places
            .iter()
            .map(|x| {
                let rest = relate(&at, *combinator, *x);
                let here = match rest {
                    Tri::No => Tri::No,
                    rest => compound(part, *x, ask).and(rest),
                };
                (*x, here)
            })
            .collect();
    }
    own.and(relate(&at, s.rest[left.len()].0, node))
}

/// The known siblings before an element.
fn before(page: &Page, node: usize) -> &[usize] {
    let row = page.row(node).0;
    &row[..row.binary_search(&node).unwrap_or(0)]
}

fn compound(parts: &[Simple], node: usize, ask: Ask) -> Tri {
    if !ask.spend(1) {
        return Tri::Unknown;
    }
    let mut result = Tri::Yes;
    for s in parts {
        result = result.and(simple(s, node, ask));
        if result == Tri::No {
            break;
        }
    }
    result
}

/// `:has()` with these selectors, each of which starts with the element itself.
fn inside(list: &[Complex], node: usize, ask: Ask) -> Tri {
    // Browsers drop this, or treat it as matching nothing.
    if ask.anchor.is_some() {
        return Tri::Unknown;
    }
    let page = ask.page;
    let ask = Ask {
        depth: ask.depth + 1,
        scope: None,
        anchor: Some(node),
        ..ask
    };
    let mut result = Tri::No;
    for s in list {
        let beside = |c: &Combinator| matches!(c, Combinator::Next | Combinator::Later);
        let Some((first, _)) = s.rest.first() else {
            return Tri::Unknown;
        };
        let deeper = s.rest.iter().any(|r| !beside(&r.0));
        let (mut open, mut complete) = if beside(first) {
            let (row, complete) = page.row(node);
            (row[before(page, node).len() + 1..].to_vec(), complete)
        } else {
            let n = &page.nodes[node];
            (n.children.clone(), n.complete)
        };
        while let Some(x) = open.pop() {
            result = result.or(complex(s, x, ask));
            if result == Tri::Yes {
                return Tri::Yes;
            }
            if deeper {
                let n = &page.nodes[x];
                complete &= n.complete;
                open.extend(&n.children);
            }
        }
        if !complete {
            result = result.or(Tri::Unknown);
        }
    }
    result
}

/// The place of an element among its siblings: is it `a * n + b` for some `n`
/// from 0, counting from one end those that are like it?
fn place(
    node: usize,
    last: bool,
    (a, b): (i64, i64),
    like: impl Fn(usize) -> Tri,
    ask: Ask,
) -> Tri {
    let own = like(node);
    let (row, complete) = ask.page.row(node);
    if own == Tri::No {
        return Tri::No;
    }
    let at = before(ask.page, node).len();
    let others = if last { &row[at + 1..] } else { &row[..at] };
    if !complete || !ask.spend(others.len()) {
        return Tri::Unknown;
    }
    let mut position = 1;
    for x in others {
        match like(*x) {
            Tri::Yes => position += 1,
            Tri::No => {}
            Tri::Unknown => return Tri::Unknown,
        }
    }
    let distance = position - b;
    own.and(yes(match a {
        0 => distance == 0,
        a => distance % a == 0 && distance / a >= 0,
    }))
}

/// Do two elements have the same name?
fn same_type(page: &Page, a: usize, b: usize) -> Tri {
    match (page.nodes[a].tag(), page.nodes[b].tag()) {
        _ if a == b => Tri::Yes,
        (Some(a), Some(b)) => yes(a.eq_ignore_ascii_case(b)),
        _ => Tri::Unknown,
    }
}

fn simple(s: &Simple, node: usize, ask: Ask) -> Tri {
    let e = &ask.page.nodes[node].element;
    let inner = Ask {
        depth: ask.depth + 1,
        ..ask
    };
    let any = |l: &[Complex]| l.iter().fold(Tri::No, |r, c| r.or(complex(c, node, inner)));
    let is_scope = || ask.scope.map_or(Tri::Unknown, |root| yes(node == root));
    // What was not mentioned is missing, or open.
    let missing = if e.exact { Tri::No } else { Tri::Unknown };
    match s {
        Simple::Universal => Tri::Yes,
        Simple::Type(t) => match &e.tag {
            // `foreignObject` keeps its case, but the selector has lost it.
            Some(tag) if tag.eq_ignore_ascii_case(t) => match camel(tag) {
                true => Tri::Unknown,
                false => Tri::Yes,
            },
            Some(_) => Tri::No,
            None => Tri::Unknown,
        },
        Simple::Class(c) if e.classes.contains(c) => Tri::Yes,
        Simple::Class(c) if e.absent_classes.contains(c) || e.unselected.contains(c) => Tri::No,
        Simple::Class(_) => missing,
        Simple::Id(i) => match value(e, "id") {
            Some(v) => yes(v == i),
            None => missing,
        },
        Simple::Attr {
            name,
            op,
            value: want,
            ignore_case,
        } => {
            let classes;
            let unclear = |n: &String| n.eq_ignore_ascii_case(name);
            let have = if name == "class" && value(e, name).is_none() {
                if !e.exact {
                    return Tri::Unknown;
                }
                classes = e.classes.join(" ");
                (!e.classes.is_empty()).then_some(classes.as_str())
            } else {
                value(e, name)
            };
            match have {
                Some(_) if e.attrs.iter().any(|a| unclear(&a.0) && camel(&a.0)) => Tri::Unknown,
                Some(_) if *op != AttrOp::Exists && e.unclear.iter().any(unclear) => Tri::Unknown,
                Some(have) => attribute(name, have, *op, want, *ignore_case),
                None if e.absent.iter().any(|a| a.eq_ignore_ascii_case(name)) => Tri::No,
                // Inline styles are not part of a description.
                None if name == "style" => Tri::Unknown,
                None => missing,
            }
        }
        Simple::PseudoClass(p) if p == "scope" => is_scope(),
        // Some of them look at everything above.
        Simple::PseudoClass(p) => match ask.spend(ask.page.above(node).count() / 8) {
            true => state(p, node, ask),
            false => Tri::Unknown,
        },
        Simple::Is(l) | Simple::Where(l) => any(l),
        Simple::Not(l) => not(any(l)),
        Simple::Opaque { text, .. } if text == SCOPE_ROOT => is_scope(),
        Simple::Opaque { text, .. } if text == HAS_ANCHOR => {
            ask.anchor.map_or(Tri::Unknown, |a| yes(node == a))
        }
        // Any namespace.
        Simple::Opaque { text, .. } if text == "*|" => Tri::Yes,
        Simple::Opaque { text, .. } if e.states.iter().any(|s| s.0 == *text) => {
            yes(has(&e.states, text, true))
        }
        Simple::Opaque { text, .. }
            if (text.starts_with("lang(") || text.starts_with("dir("))
                && !ask.spend(ask.page.above(node).count() / 8) =>
        {
            Tri::Unknown
        }
        Simple::Opaque { text, .. } if text.starts_with("lang(") => {
            let name = language_name(text[5..].trim_end_matches(')'));
            name.map_or(Tri::Unknown, |n| language(ask.page, node, n))
        }
        Simple::Opaque { text, .. } if text.starts_with("dir(") => {
            match text[4..]
                .trim_end_matches(')')
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "ltr" => not(right_to_left(ask.page, node)),
                "rtl" => right_to_left(ask.page, node),
                _ => Tri::Unknown,
            }
        }
        Simple::Opaque { text, .. } => match structural(text) {
            Some(Structural::Has(l)) => inside(&l, node, ask),
            Some(Structural::Nth {
                last,
                of_type,
                a,
                b,
                of,
            }) => {
                let like = |x: usize| match &of {
                    _ if of_type => same_type(ask.page, node, x),
                    Some(l) => l.iter().fold(Tri::No, |r, c| r.or(complex(c, x, inner))),
                    None => Tri::Yes,
                };
                place(node, last, (a, b), like, ask)
            }
            None => Tri::Unknown,
        },
    }
}

/// Is this a name with capitals inside, as SVG has them?
pub fn camel(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.contains(|c: char| c.is_ascii_uppercase())
}

fn yes(b: bool) -> Tri {
    if b { Tri::Yes } else { Tri::No }
}

fn value<'a>(e: &'a Element, name: &str) -> Option<&'a str> {
    let found = e.attrs.iter().find(|a| a.0.eq_ignore_ascii_case(name));
    found.map(|a| a.1.as_str())
}

fn attribute(name: &str, have: &str, op: AttrOp, want: &str, ignore_case: Option<bool>) -> Tri {
    let exact = attr_matches(have, op, want);
    let folded = attr_matches(&have.to_ascii_lowercase(), op, &want.to_ascii_lowercase());
    match ignore_case {
        Some(true) => yes(folded),
        Some(false) => yes(exact),
        // Some attributes of HTML, such as `type`, ignore case by themselves.
        None if exact == folded || name.starts_with("data-") || name.starts_with("aria-") => {
            yes(exact)
        }
        None => Tri::Unknown,
    }
}

fn state(name: &str, node: usize, ask: Ask) -> Tri {
    let page = ask.page;
    let e = &page.nodes[node].element;
    if let Some((_, on)) = e.states.iter().find(|s| s.0 == name) {
        return yes(*on);
    }
    let first = |last: bool, of_type: bool| {
        let like = |x: usize| match of_type {
            true => same_type(page, node, x),
            false => Tri::Yes,
        };
        place(node, last, (0, 1), like, ask)
    };
    match name {
        "first-child" => return first(false, false),
        "last-child" => return first(true, false),
        "only-child" => return first(false, false).and(first(true, false)),
        "first-of-type" => return first(false, true),
        "last-of-type" => return first(true, true),
        "only-of-type" => return first(false, true).and(first(true, true)),
        "empty" => {
            let n = &page.nodes[node];
            return match n.text {
                _ if !n.children.is_empty() => Tri::No,
                Some(true) => Tri::No,
                Some(false) if n.complete => Tri::Yes,
                _ => Tri::Unknown,
            };
        }
        _ => {}
    }
    let alone = page.nodes[node].parent.is_none();
    let Some(tag) = e.tag.as_deref().map(str::to_ascii_lowercase) else {
        return if name == "root" && !alone {
            Tri::No
        } else {
            Tri::Unknown
        };
    };
    if name == "root" {
        return match tag.as_str() {
            "html" => Tri::Yes,
            // The root of a file of its own, or not.
            "svg" if alone => Tri::Unknown,
            _ => Tri::No,
        };
    }
    match ONLY.iter().find(|o| o.0 == name) {
        // Custom elements can take part in forms.
        Some(_) if tag.contains('-') => Tri::Unknown,
        Some((_, tags)) if !tags.contains(&tag.as_str()) => Tri::No,
        Some(_) if name == "disabled" => disabled(&tag, node, page),
        Some(_) if name == "enabled" => not(disabled(&tag, node, page)),
        _ if tag.contains('-') => Tri::Unknown,
        _ => decided(name, &tag, node, page),
    }
}

/// For an element that can be. The attribute counts, and what is around it:
/// an `optgroup` for its options, and a `fieldset` for the others, except in
/// its first `legend`. No for all other elements.
pub(crate) fn disabled(tag: &str, node: usize, page: &Page) -> Tri {
    if !CONTROLS.contains(&tag) {
        return Tri::No;
    }
    let own = |i: usize| {
        let e = &page.nodes[i].element;
        if let Some((_, on)) = e.states.iter().find(|s| s.0 == "disabled") {
            return yes(*on);
        }
        let absent = |a: &String| a.eq_ignore_ascii_case("disabled");
        match value(e, "disabled") {
            Some(_) => Tri::Yes,
            None if e.exact || e.absent.iter().any(absent) => Tri::No,
            None => Tri::Unknown,
        }
    };
    let is = |i: usize, name: &str| match page.nodes[i].tag() {
        Some(t) => yes(t.eq_ignore_ascii_case(name)),
        None => Tri::Unknown,
    };
    // In some browsers, a list that is disabled disables what is in it.
    let select = |x: usize| match is(x, "select") {
        Tri::No => Tri::No,
        t => t.and(disabled("select", x, page)).and(Tri::Unknown),
    };
    let mut result = own(node);
    if tag == "optgroup" {
        for x in page.above(node) {
            result = result.or(select(x));
        }
        if !page.whole() {
            result = result.or(Tri::Unknown);
        }
        return result;
    }
    let mut below = node;
    for x in page.above(node) {
        if tag == "option" {
            // Browsers differ in how far away it may be.
            let near = if below == node {
                Tri::Yes
            } else {
                Tri::Unknown
            };
            result = result.or(is(x, "optgroup").and(own(x)).and(near));
            result = result.or(select(x));
        } else {
            let mut spared = is(below, "legend");
            if spared == Tri::Yes {
                let (row, complete) = page.row(below);
                let mut others = row.iter().take_while(|o| **o != below);
                spared = match others.any(|o| is(*o, "legend") == Tri::Yes) {
                    true => Tri::No,
                    false if complete => Tri::Yes,
                    false => Tri::Unknown,
                };
            }
            // It is spared only as something in the legend, not as the legend.
            result = result.or(is(x, "fieldset").and(own(x)).and(not(spared)));
        }
        below = x;
    }
    if !page.whole() {
        result = result.or(Tri::Unknown);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_syntax::selector::parse_list;

    fn element(tag: &str, classes: &[&str], attrs: &[(&str, &str)]) -> Element {
        Element {
            tag: Some(tag.into()),
            classes: classes.iter().map(|c| c.to_string()).collect(),
            attrs: attrs
                .iter()
                .map(|a| (a.0.to_string(), a.1.to_string()))
                .collect(),
            exact: true,
            ..Element::default()
        }
    }

    fn check(e: &Element, cases: &[(&str, Tri)]) {
        for (s, want) in cases {
            let list = parse_list(s, None).unwrap();
            let page = Page::from(e);
            assert_eq!(matches(&list[0], &page, page.subject), *want, "{s}");
        }
    }

    use Tri::{No, Unknown, Yes};

    #[test]
    fn one_element() {
        let mut e = element("button", &["a", "b-c"], &[("id", "x"), ("data-k", "Vw")]);
        let cases = [
            ("*", Yes, Yes),
            ("button.a#x", Yes, Yes),
            ("*|button", Yes, Yes),
            ("svg|button", Unknown, Unknown),
            ("i", No, No),
            (".z", No, Unknown),
            ("[hidden]", No, Unknown),
            ("[style]", Unknown, Unknown),
            ("[data-k=vw]", No, No),
            ("[data-k=vw i]", Yes, Yes),
            ("[id=X]", Unknown, Unknown),
            ("[class~=a][class^=a][class$=c]", Yes, Unknown),
            (":not(.z, i)", Yes, Unknown),
            (":is(.z, .a)", Yes, Yes),
            (".a:hover", Unknown, Unknown),
            (".z:hover", No, Unknown),
            ("i .a", Unknown, Unknown),
            ("i .z", No, Unknown),
            ("i + .a", Unknown, Unknown),
            (":disabled", Unknown, Unknown),
            (":checked", No, No),
            (":root", No, No),
            (".a:has(i)", Unknown, Unknown),
            (".a::before", No, No),
        ];
        check(&e, &cases.map(|c| (c.0, c.1)));
        e.exact = false;
        check(&e, &cases.map(|c| (c.0, c.2)));
        let off = element("button", &[], &[("disabled", "")]);
        check(&off, &[(":disabled", Yes), (":enabled", No)]);
        check(
            &element("x-y", &[], &[("disabled", "")]),
            &[(":disabled", Unknown)],
        );
    }

    #[test]
    fn parents() {
        let mut e = element("b", &["t"], &[]);
        e.parents = vec![element("p", &["in"], &[]), element("div", &["out"], &[])];
        check(
            &e,
            &[
                (".in > .t", Yes),
                (".out > .t", No),
                (".out .t", Yes),
                (".out > .in > .t", Yes),
                (".in .out .t", Unknown),
                (".far .t", Unknown),
                (".far > .out .t", Unknown),
                (".far > .in > .t", No),
                (":is(.out > p) > b", Yes),
                (":not(.out *)", No),
                (":not(.in) > .t", No),
                (".in > .in > .t", No),
            ],
        );
        e.parents.push(element("html", &[], &[]));
        check(
            &e,
            &[
                (".far .t", No),
                (":not(.far *)", Yes),
                (":root .t", Yes),
                ("html > .out .t", Yes),
                ("* > html", No),
            ],
        );
    }

    #[test]
    fn states_and_what_follows_from_them() {
        let ask = |own: &[(&str, bool)], outer: &[(&str, bool)], quiet: bool| {
            let states = |l: &[(&str, bool)]| l.iter().map(|s| (s.0.to_string(), s.1)).collect();
            let mut e = element("input", &["t"], &[("type", "checkbox")]);
            e.parents = vec![element("div", &["p"], &[]), element("html", &[], &[])];
            e.states = states(own);
            e.parents[0].states = states(outer);
            e.quiet = quiet;
            let mut page = Page::from(&e);
            settle(&mut page);
            move |s: &str| matches(&parse_list(s, None).unwrap()[0], &page, page.subject)
        };
        let none = ask(&[], &[], true);
        for s in [
            ".t:hover",
            ".p:hover .t",
            ".t:focus-visible",
            ":focus-within .t",
        ] {
            assert_eq!(none(s), No, "{s}");
            assert_eq!(ask(&[], &[], false)(s), Unknown, "{s}");
        }
        // In a page, and not in a disabled fieldset.
        assert_eq!(none(".t:disabled"), No);
        assert_eq!(none(".t:enabled"), Yes);
        assert_eq!(none(".t:checked"), Unknown);
        assert_eq!(none(".t:first-child"), Unknown);
        assert_eq!(none(".t:not(:hover)"), Yes);

        let hover = ask(&[("hover", true)], &[], true);
        for (s, want) in [
            (".t:hover", Yes),
            (".p:hover > .t", Yes),
            (".t:active", No),
            (".t:focus", No),
        ] {
            assert_eq!(hover(s), want, "{s}");
        }
        assert_eq!(ask(&[("hover", true)], &[], false)(".t:focus"), Unknown);
        assert_eq!(ask(&[("active", true)], &[], true)(".t:hover"), Unknown);

        let focus = ask(&[("focus", true)], &[], true);
        for (s, want) in [
            (".t:focus", Yes),
            (".t:focus-visible", Unknown),
            (".p:focus-within .t", Yes),
            (".p:focus .t", No),
            (".t:hover", No),
        ] {
            assert_eq!(focus(s), want, "{s}");
        }
        assert_eq!(
            ask(&[("focus-within", true)], &[], true)(".t:focus"),
            Unknown
        );
        assert_eq!(ask(&[], &[("hover", true)], true)(".p:hover .t"), Yes);
        assert_eq!(ask(&[], &[("hover", true)], true)(".t:hover"), No);

        let off = ask(&[("checked", false), ("disabled", true)], &[], false);
        assert_eq!(off(".t:checked"), No);
        assert_eq!(off(".t:enabled"), No);
        assert_eq!(off(".t:hover"), Unknown);
        assert_eq!(
            ask(&[("only-child", true)], &[], false)(":first-of-type"),
            Yes
        );
        assert_eq!(
            ask(&[("first-of-type", false)], &[], false)(":only-child"),
            No
        );
        assert!(is_state("hover") && is_state("checked"));
        assert!(!is_state("before") && !is_state("root") && !is_state("hovr"));
    }

    #[test]
    fn disabled_by_what_is_around() {
        let mut e = element("input", &[], &[]);
        e.parents = vec![element("fieldset", &[], &[]), element("html", &[], &[])];
        check(&e, &[(":disabled", No), (":enabled", Yes)]);
        let mut open = e.clone();
        open.parents[0].exact = false;
        check(&open, &[(":disabled", Unknown), (":enabled", Unknown)]);
        let mut stated = e.clone();
        stated.parents[0].states.push(("disabled".into(), true));
        check(&stated, &[(":disabled", Yes)]);
        let mut off = e.clone();
        off.parents[0]
            .attrs
            .push(("disabled".into(), String::new()));
        check(&off, &[(":disabled", Yes), (":enabled", No)]);
        // Perhaps in the first `legend`, perhaps in another.
        off.parents.insert(0, element("legend", &[], &[]));
        check(&off, &[(":disabled", Unknown)]);
        // Not known what else is around it.
        e.parents.pop();
        check(&e, &[(":disabled", Unknown), (":enabled", Unknown)]);
    }

    #[test]
    fn scopes() {
        use Proximity::{Steps, Unknown as Far};
        let parse = |t: &str| parse_list(t, None).unwrap();
        let mut e = element("i", &["t"], &[]);
        e.parents = vec![
            element("p", &["c"], &[]),
            element("div", &["b"], &[]),
            element("div", &["b", "a"], &[]),
            element("html", &[], &[]),
        ];
        let ask = |root: &str, limit: &str, s: &str, e: &Element| {
            let scoped = |t: &str| ubis_syntax::selector::parse_scoped(t).unwrap();
            let scope = Scope {
                root: parse(root),
                limit: if limit.is_empty() {
                    vec![]
                } else {
                    scoped(limit)
                },
            };
            matches_in(&scoped(s)[0], &[&scope], &Page::from(e))
        };
        for (root, limit, s, want) in [
            (".b", "", ".t", (Yes, Steps(2))),
            (".a", "", ".t", (Yes, Steps(3))),
            (".x", "", ".t", (No, Far)),
            (".b", "", ".t:hover", (Unknown, Steps(2))),
            // Below the root, unless it says `:scope` or `&`.
            (".t", "", ".t", (No, Far)),
            (".t", "", ":scope", (Yes, Steps(0))),
            (".t", "", "&", (Yes, Steps(0))),
            (".c", "", ".b .t", (No, Far)),
            (".c", "", ".b & .t", (Yes, Steps(1))),
            (".c", "", ":is(.b .t)", (Yes, Steps(1))),
            // The nearest root for which it matches.
            (".b", "", ":scope > .b .t", (Yes, Steps(3))),
            (".b", "", "> .c > .t", (Yes, Steps(2))),
            // Limits.
            (".b", ".c", ".t", (No, Far)),
            (".b", ".b", ".t", (Yes, Steps(2))),
            (".b", ".t", ".t", (No, Far)),
            (".a", "> .c", ".t", (Yes, Steps(3))),
            (".a", "> .b", ".t", (No, Far)),
            (".b", ".a .c", ".t", (Yes, Steps(2))),
            // Which root it is depends on the state.
            (".b", "", ":scope:hover .t", (Unknown, Far)),
        ] {
            assert_eq!(ask(root, limit, s, &e), want, "({root}) to ({limit}) {s}");
        }
        e.parents.pop();
        assert_eq!(ask(".b", "", ".t", &e), (Yes, Steps(2)));
        assert_eq!(ask(".x", "", ".t", &e), (Unknown, Far));
        assert_eq!(ask(".x", "", ".u", &e), (No, Far));
    }

    #[test]
    fn long_selectors_and_deep_lists_end() {
        let mut e = element("i", &[], &[]);
        e.parents = vec![element("i", &[], &[]); 60];
        let long = format!("{} b", vec!["i"; 300].join(" "));
        let deep = format!("{}i{}", ":not(i > ".repeat(12), ")".repeat(12));
        for s in [long, deep] {
            if let Ok(list) = parse_list(&s, None) {
                let page = Page::from(&e);
                matches(&list[0], &page, page.subject);
            }
        }
    }

    const HTML: &str = "<html><body><main class=m>\
        <h2 class=a>x</h2><p class=b>x</p><p class='b c'><i class=t></i><b></b></p>\
        <ul class=l><li class=x></li><li></li><li class=x><i class=u>x</i></li></ul>\
        <fieldset disabled><legend><input class=f></legend><legend><input class=g></legend>\
        <input class=h></fieldset></main></body></html>";

    #[test]
    fn siblings_and_what_is_inside() {
        for (at, s, want) in [
            (".b.c", ".a + .b + .b", Yes),
            (".b.c", ".a + .c", No),
            (".b.c", ".a ~ .c", Yes),
            (".b.c", ".c ~ .c", No),
            (".u", ".a ~ .l > .x + li ~ .x .u", Yes),
            (".u", ".x + .x > .u", No),
            (".u", "li:not(.x) + li .u", Yes),
            ("ul", ":first-child", No),
            ("h2", ":first-child:not(:last-child):only-of-type", Yes),
            ("p.c", ":nth-child(3):nth-of-type(2):nth-last-child(3)", Yes),
            ("p.c", ":nth-child(2n):nth-child(odd)", No),
            ("p.c", ":nth-child(2 of .b)", Yes),
            ("p.c", ":nth-last-child(1 of .b):last-of-type", Yes),
            ("p.c", ":nth-child(-n + 2)", No),
            ("p.c", ":nth-child(n + 2)", Yes),
            ("li:nth-child(3)", ":nth-child(1 of :hover)", Unknown),
            ("li:nth-child(2)", ":empty", Yes),
            ("li:nth-child(3)", ":empty", No),
            ("i.u", ":empty", No),
            ("ul", ":has(.u)", Yes),
            ("ul", ":has(> .u)", No),
            ("ul", ":has(> .x + li > .u)", No),
            ("ul", ":has(> .x + li + .x > .u)", Yes),
            ("ul", ":has(.l .u)", No),
            ("ul", ":has(:is(.l .u))", Yes),
            ("h2", ":has(+ .b)", Yes),
            ("h2", ":has(+ .c)", No),
            ("h2", ":has(~ .l .u)", Yes),
            ("h2", ":has(~ .c > .u)", No),
            ("ul", ":has(.u:hover)", Unknown),
            ("ul", ":has(:has(.u))", Unknown),
            ("ul", ":not(:has(.t))", Yes),
            ("main", ":has(.a ~ ul)", Yes),
            ("html", ":first-child:only-of-type:not(:has(+ *))", Yes),
            (".f", ":disabled", No),
            (".g", ":disabled", Yes),
            (".h", ":disabled", Yes),
            ("h2", "ns|h2", Unknown),
        ] {
            let mut page = Page::read(HTML).unwrap();
            page.select(at).unwrap();
            let list = parse_list(s, None).unwrap();
            assert_eq!(matches(&list[0], &page, page.subject), want, "{at}: {s}");
        }
        // One line of parents says little about the rest.
        let mut e = element("b", &["t"], &[]);
        e.parents = vec![element("p", &["in"], &[]), element("html", &[], &[])];
        let line = [
            ("i + .t", Unknown),
            ("i + .z", No),
            (".in:has(.t)", No),
            (".in:has(.t) .t", Yes),
            (".in:has(.z) .t", Unknown),
            (".t:has(i)", Unknown),
            (".t:first-child", Unknown),
            (".t:nth-child(1 of .z)", No),
            ("html:first-child .t", Yes),
        ];
        check(&e, &line);
    }

    #[test]
    fn states_of_others() {
        let ask = |at: &str, states: &[&str], of: &[&str]| {
            let mut page = Page::read(HTML).unwrap();
            page.select(at).unwrap();
            page.subject().quiet = true;
            for s in states {
                page.subject().states.push((s.to_string(), true));
            }
            for s in of {
                page.state(s).unwrap();
            }
            settle(&mut page);
            move |s: &str| matches(&parse_list(s, None).unwrap()[0], &page, page.subject)
        };
        let none = ask(".l", &[], &[]);
        assert_eq!(none("p:hover ~ .l"), No);
        assert_eq!(none(".l:has(:hover, :focus)"), No);
        let hover = ask(".l", &["hover"], &[]);
        assert_eq!(hover("p:hover ~ .l"), No);
        assert_eq!(hover(".m:hover .l"), Yes);
        // Over the list may be over one of its items.
        assert_eq!(hover(".l:has(> :hover)"), Unknown);
        assert_eq!(hover(".l:has(:focus)"), No);
        let focus = ask(".l", &["focus"], &[]);
        assert_eq!(focus(".l:has(:focus)"), No);
        assert_eq!(ask(".l", &["focus-within"], &[])(".l:has(:focus)"), Unknown);
        let other = ask(".l", &[], &["p.c:hover", ".f:focus:checked"]);
        assert_eq!(other("p:hover ~ .l"), Yes);
        assert_eq!(other("p.b:not(.c):hover ~ .l"), No);
        assert_eq!(other(".m:has(:focus:checked) .l"), Yes);
        assert_eq!(other("body:focus-within .l:not(:hover)"), Yes);
        assert_eq!(other(".l:has(~ :focus-within)"), Yes);
        assert_eq!(other(".l:has(~ :focus)"), No);
    }

    #[test]
    fn scopes_in_scopes() {
        let read = |t: &str| ubis_syntax::selector::parse_scoped(t).unwrap();
        let ask = |outer: (&str, &str), inner: (&str, &str), s: &str| {
            let list = |t: &str| if t.is_empty() { vec![] } else { read(t) };
            let outer = Scope {
                root: parse_list(outer.0, None).unwrap(),
                limit: list(outer.1),
            };
            let inner = Scope {
                root: read(inner.0),
                limit: list(inner.1),
            };
            let mut page = Page::read(HTML).unwrap();
            page.select(".u").unwrap();
            matches_in(&read(s)[0], &[&outer, &inner], &page)
        };
        for (outer, inner, s, want) in [
            ((".m", ""), (".l", ""), ".u", Yes),
            ((".l", ""), (".m", ""), ".u", No),
            ((".l", ""), (".l", ""), ".u", No),
            ((".l", ""), (":scope", ""), ".u", Yes),
            ((".l", ""), ("> .x", ""), ".u", Yes),
            ((".m", ""), ("> .x", ""), ".u", No),
            ((".m", ".x"), (".l", ""), ".u", No),
            ((".m", ".l"), (".x", ""), ".u", No),
            ((".m", ".a"), (".x", ""), ":scope > .u", Yes),
            ((".m", ""), (".l", "> .x"), ".u", No),
            ((".m", ""), ("body .l", ""), ".u", No),
        ] {
            let got = ask(outer, inner, s);
            assert_eq!(got.0, want, "{outer:?} {inner:?} {s}");
        }
        assert_eq!(ask((".m", ""), (".l", ""), ".u").1, Proximity::Steps(2));
    }
}
