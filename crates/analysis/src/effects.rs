//! Classes that do nothing on an element, because others that it has too set
//! the same properties and win. `class="p-4 p-8"` is one, whatever wrote the
//! stylesheet.
//!
//! Overriding is how CSS works, so a class only counts if nothing at all is
//! left of it: `btn btn-primary` is fine.

use crate::ir::{Decl, Ir};
use crate::matching::valid;
use crate::support::everywhere;
use crate::validity::accepted;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use ubis_cascade::Tri;
use ubis_cascade::precedence::{Criterion, compare};
use ubis_cascade::property::write_set;
use ubis_cascade::selector::{AttrOp, Complex, Compound, Simple};
use ubis_syntax::{Kind, Span, lex};

/// One selector of a list, by rule.
type Place = (usize, usize);

pub struct Effects<'a> {
    ir: &'a Ir,
    /// By class: selectors that are about the element with that class.
    own: HashMap<&'a str, Vec<Place>>,
    /// Classes that matter in another way, for example for what is inside.
    more: HashSet<String>,
    /// `[class^="icon-"]` and the like.
    patterns: Vec<&'a str>,
    /// The declarations of each rule.
    decls: Vec<Vec<usize>>,
    /// Rules that every browser takes, as far as their selectors go.
    everywhere: Vec<bool>,
}

/// Why a class does nothing.
#[derive(Debug)]
pub struct Shadow {
    /// The classes that win, each with one of its declarations, and one
    /// declaration of this class that it beats.
    pub by: Vec<(String, usize, usize)>,
    /// What decides, if it is the same everywhere.
    pub criterion: Option<Criterion>,
}

/// Longer lists of classes are not looked at.
const MAX_CLASSES: usize = 100;

impl<'a> Effects<'a> {
    /// The model of stylesheets that a page loads together.
    pub fn new(ir: &'a Ir) -> Effects<'a> {
        let mut out = Effects {
            ir,
            own: HashMap::new(),
            more: HashSet::new(),
            patterns: Vec::new(),
            decls: vec![Vec::new(); ir.rules.len()],
            everywhere: Vec::with_capacity(ir.rules.len()),
        };
        for (i, d) in ir.decls.iter().enumerate() {
            out.decls[d.rule].push(i);
        }
        for (i, r) in ir.rules.iter().enumerate() {
            let valid = r.selectors.as_ref().is_some_and(|l| l.iter().all(valid));
            out.everywhere.push(valid);
            // A scope begins or ends at elements with these.
            for s in r
                .scopes
                .iter()
                .flatten()
                .flat_map(|s| s.root.iter().chain(&s.limit))
            {
                for part in s.first.iter().chain(s.rest.iter().flat_map(|(_, c)| c)) {
                    out.other(part);
                }
            }
            if r.scopes.iter().any(Option::is_none) {
                let heads = r.conditions.iter().map(|c| c.text.as_str());
                heads.for_each(|text| out.named(text));
            }
            let Some(list) = &r.selectors else {
                // Not understood; its classes are taken to matter.
                out.named(&r.text);
                continue;
            };
            for (k, s) in list.iter().enumerate() {
                // Nesting and `@scope` have a place that is not in the selector.
                let alone = s.rest.is_empty() && r.scopes.is_empty() && !r.text.contains(" / ");
                for part in &s.first {
                    match part {
                        Simple::Class(c) if alone => {
                            out.own.entry(c).or_default().push((i, k));
                        }
                        _ => out.other(part),
                    }
                }
                for part in s.rest.iter().flat_map(|(_, c)| c) {
                    out.other(part);
                }
            }
        }
        out
    }

    /// Every class in this text matters.
    fn named(&mut self, text: &str) {
        for pair in lex(text).tokens.windows(2) {
            if let (Kind::Delim('.'), Kind::Ident(name)) = (&pair[0].kind, &pair[1].kind) {
                self.more.insert(name.clone());
            }
        }
    }

    fn other(&mut self, part: &'a Simple) {
        match part {
            Simple::Class(c) => {
                self.more.insert(c.clone());
            }
            Simple::Attr {
                name, op, value, ..
            } if name == "class" => {
                if *op != AttrOp::Exists {
                    self.patterns.push(value);
                }
            }
            Simple::Is(l) | Simple::Where(l) | Simple::Not(l) => {
                for s in l {
                    for part in s.first.iter().chain(s.rest.iter().flat_map(|(_, c)| c)) {
                        self.other(part);
                    }
                }
            }
            Simple::Opaque { text, .. } => {
                let tokens = lex(text).tokens;
                for t in &tokens {
                    if let Kind::Ident(name) = &t.kind {
                        self.more.insert(name.clone());
                    }
                }
            }
            _ => {}
        }
    }

    /// Where a declaration is.
    pub fn place(&self, decl: usize) -> (usize, Span) {
        let d = &self.ir.decls[decl];
        (self.ir.rule_of(d).source, d.span)
    }

    /// Is there a selector with this class?
    pub fn knows(&self, class: &str) -> bool {
        self.own.contains_key(class) || self.more.contains(class)
    }

    /// Every class in a selector.
    pub fn classes(&self) -> impl Iterator<Item = &str> {
        let more = self.more.iter().map(String::as_str);
        self.own.keys().copied().chain(more)
    }

    pub fn has_patterns(&self) -> bool {
        !self.patterns.is_empty()
    }

    /// Does a selector such as `[class^="icon-"]` look for it?
    pub fn matched(&self, class: &str) -> bool {
        let mut patterns = self.patterns.iter();
        patterns.any(|p| class.contains(p) || p.contains(class))
    }

    /// Does `class` do nothing where the `others` are too? `None` also where
    /// that cannot be said.
    pub fn shadow(&self, class: &str, others: &[&str]) -> Option<Shadow> {
        if others.len() > MAX_CLASSES
            || others.contains(&class)
            || self.more.contains(class)
            || self.matched(class)
        {
            return None;
        }
        let mut by: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        let mut criteria = HashSet::new();
        let mut differs = false;
        for &(rule, k) in self.own.get(class)? {
            let selector = &self.ir.rules[rule].selectors.as_ref()?[k];
            for &i in &self.decls[rule] {
                let d = &self.ir.decls[i];
                // Browsers skip it, so it is no reason to keep the class.
                if accepted(&d.name, &d.value) == Tri::No {
                    continue;
                }
                for part in parts(&d.name)? {
                    let (name, j, c) = others
                        .iter()
                        .find_map(|o| self.beats(o, others, part, d, selector))?;
                    let e = &self.ir.decls[j];
                    differs |= e.name != d.name || e.value != d.value;
                    by.entry(name).or_insert((j, i));
                    criteria.insert(c as u8);
                    if hides(d) || hides(e) {
                        return None;
                    }
                }
            }
        }
        let criterion = [
            Criterion::Importance,
            Criterion::Layer,
            Criterion::Specificity,
            Criterion::Order,
        ]
        .into_iter()
        .find(|c| criteria.len() == 1 && criteria.contains(&(*c as u8)));
        (differs && !by.is_empty()).then(|| Shadow {
            by: by
                .into_iter()
                .map(|(n, (j, i))| (n.to_string(), j, i))
                .collect(),
            criterion,
        })
    }

    /// A declaration of the class `other` that sets this part of a property
    /// wherever `d` applies, and wins.
    fn beats<'o>(
        &self,
        other: &'o str,
        all: &[&str],
        part: &str,
        d: &Decl,
        selector: &Complex,
    ) -> Option<(&'o str, usize, Criterion)> {
        let ir = self.ir;
        let rule = ir.rule_of(d);
        for &(r, k) in self.own.get(other)? {
            let theirs = &ir.rules[r];
            let s = &theirs.selectors.as_ref()?[k];
            if !self.everywhere[r]
                || s.pseudo_element != selector.pseudo_element
                || !theirs
                    .conditions
                    .iter()
                    .all(|c| rule.conditions.contains(c))
                || !holds(&s.first, all, &selector.first)
            {
                continue;
            }
            for &j in &self.decls[r] {
                let e = &ir.decls[j];
                if !parts(&e.name).is_some_and(|p| p.contains(&part))
                    || accepted(&e.name, &e.value) != Tri::Yes
                    || !everywhere(&e.name, &e.value)
                    // It takes the value from the next declaration, such as `d`.
                    || e.value.to_ascii_lowercase().starts_with("revert")
                {
                    continue;
                }
                let (order, criterion) =
                    compare(&ir.precedence(e, s), &ir.precedence(d, selector))?;
                if order == Ordering::Greater {
                    return Some((other, j, criterion));
                }
            }
        }
        None
    }
}

/// Hidden for now: a script shows it later by changing the classes.
fn hides(d: &Decl) -> bool {
    matches!(
        (d.name.as_str(), d.value.as_str()),
        ("display", "none") | ("visibility", "hidden") | ("opacity", "0")
    )
}

/// Everything a property sets. `None` for one that is not known.
fn parts(name: &str) -> Option<Vec<&str>> {
    if name.starts_with("--") {
        return Some(vec![name]);
    }
    write_set(name)
}

/// Does an element match, that has these classes and matches `given`?
fn holds(compound: &Compound, classes: &[&str], given: &Compound) -> bool {
    compound.iter().all(|s| match s {
        Simple::Universal => true,
        Simple::Class(c) => classes.contains(&c.as_str()) || given.contains(s),
        _ => given.contains(s),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::build;
    use ubis_syntax::parse;

    fn shadowed(css: &str, classes: &str) -> String {
        let ir = build(&[(css, &parse(css))]);
        let effects = Effects::new(&ir);
        let all: Vec<&str> = classes.split(' ').collect();
        let mut out = Vec::new();
        for c in &all {
            let others: Vec<&str> = all.iter().copied().filter(|o| o != c).collect();
            if let Some(s) = effects.shadow(c, &others) {
                let by: Vec<_> = s.by.iter().map(|b| b.0.as_str()).collect();
                out.push(format!("{c}<{}", by.join("+")));
            }
        }
        out.join(" ")
    }

    #[test]
    fn classes_that_do_nothing() {
        let css = ".p-4{padding:1rem} .p-8{padding:2rem} .px-2{padding-left:0;padding-right:0} \
            .py-2{padding-top:0;padding-bottom:0} \
            @media (width >= 40rem){.md\\:p-1{padding:1px} .md\\:p-2{padding:2px}} \
            .hover\\:p-3:hover{padding:3px} .hidden{display:none} .flex{display:flex} \
            .btn{padding:0;color:red} .btn-big{padding:4rem} .i\\!{padding:9px!important} \
            .s{--a:1} .t{--a:2} .card .x{top:0} .x{color:red} .y{color:blue} \
            .old{color:colr(red)} .r{color:revert-layer} .z{top:0} .z::before{top:1px} .w{top:1px}";
        for (classes, want) in [
            // The order in the stylesheet decides, and not the one in markup.
            ("p-4 p-8", "p-4<p-8"),
            ("p-8 p-4", "p-4<p-8"),
            ("p-4 px-2 py-2", "p-4<px-2+py-2"),
            ("p-4 px-2", ""),
            // Other conditions, other states.
            ("p-4 md:p-1", ""),
            ("md:p-1 md:p-2", "md:p-1<md:p-2"),
            ("p-4 hover:p-3", ""),
            ("p-8 i!", "p-8<i!"),
            ("hover:p-3 i!", "hover:p-3<i!"),
            ("btn btn-big", ""),
            ("s t", "s<t"),
            // Hidden until a script shows it.
            ("flex hidden", ""),
            ("btn-big md:p-1", "md:p-1<btn-big"),
            // It matters elsewhere, or nobody knows it.
            ("x y", ""),
            ("nobody p-4", ""),
            ("y old", ""),
            ("y r", ""),
            ("z w", ""),
        ] {
            assert_eq!(shadowed(css, classes), want, "{classes}");
        }
        assert_eq!(shadowed(".a{color:red} .b{color:red}", "a b"), "");
        // The scope begins at one of them.
        for scope in ["(.a)", "(.x) to (.a)", "(.x .a > p)"] {
            let css = format!(".a{{top:0}} .b{{top:1px}} @scope {scope}{{p{{color:red}}}}");
            assert_eq!(shadowed(&css, "a b"), "", "{scope}");
        }
        // Some browser drops the rule that would win.
        for list in [
            ".b,.b::before:focus",
            ".b,.b::placeholder:hover",
            ".b,:open",
        ] {
            let css = format!(".a{{color:red}} {list}{{color:tan}}");
            assert_eq!(shadowed(&css, "a b"), "", "{list}");
        }
        // Some browser drops the declaration that would win.
        for (first, second, want) in [
            ("width:1px", "width:stretch", ""),
            ("width:1px", "width:-moz-available", ""),
            ("width:1px", "width:50cqw", "a<b"),
            ("width:1px", "width:calc(1px + 2rem)", "a<b"),
            ("width:1px", "width:calc-size(auto, size)", ""),
            ("display:grid", "display:grid-lanes", ""),
            ("display:grid", "display:flex", "a<b"),
            ("box-shadow:none", "box-shadow:inset 0 1px red", "a<b"),
        ] {
            let css = format!(".a{{{first}}} .b{{{second}}}");
            assert_eq!(shadowed(&css, "a b"), want, "{second}");
        }
        assert_eq!(shadowed(".a{color:red} .b.c{color:tan}", "a b"), "");
        assert_eq!(shadowed(".a{color:red} .b.c{color:tan}", "a b c"), "a<b");
        assert_eq!(
            shadowed(".a{top:0} .b{top:1px} [class*=a]{left:0}", "a b"),
            ""
        );
        assert_eq!(
            shadowed(".a{top:0} .a:hover{top:3px} .b{top:1px}", "a b"),
            ""
        );
        assert_eq!(
            shadowed(
                "@layer x,y; @layer y{.a{top:0}} @layer x{.b{top:1px}}",
                "a b"
            ),
            "b<a"
        );
    }
}
