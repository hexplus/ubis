//! Which recipes may live in separate files.
//!
//! Files can load in any order, and among recipes order decides much. So two
//! recipes are separated only if order never decides between them: neither
//! composes the other, and no rule of one can reach an element of the other
//! with equal weight. That leaves elements whose markup carries classes from
//! two files, which [`check`] reports. Tokens and plain CSS are not affected,
//! because recipes are then in a layer of their own.

use crate::markup::{Element, scan, script};
use crate::model::*;
use crate::{Compilation, Origin, Pruned};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use ubis_analysis::ir::{Decl, Ir};
use ubis_analysis::{Diagnostic, Severity, Source};
use ubis_cascade::Tri;
use ubis_cascade::precedence::Criterion;
use ubis_cascade::property::overlap;
use ubis_cascade::selector::{Complex, Simple};
use ubis_syntax::{Item, normalize, parse};

/// For each recipe the first member of its group, by name; `None` if it was
/// left out.
pub fn groups(
    model: &Model,
    owners: &HashMap<String, usize>,
    ir: &Ir,
    origins: &HashMap<usize, Origin>,
    pruned: Option<&Pruned>,
) -> Vec<Option<usize>> {
    let mut sets = Sets((0..model.recipes.len()).collect());
    let out = |r: usize| pruned.is_some_and(|p| p.recipes.contains(&r));
    for (i, r) in model.recipes.iter().enumerate().filter(|r| !out(r.0)) {
        for c in &r.compose {
            if let Some(c) = model.recipe(&c.name) {
                sets.join(i, c);
            }
        }
    }

    let recipe_of = |d: &Decl| origins.get(&d.span.start).and_then(|o| o.recipe);
    let mut by_property: BTreeMap<&str, Vec<(usize, &Decl)>> = BTreeMap::new();
    for d in &ir.decls {
        if let Some(r) = recipe_of(d).filter(|r| !out(*r)) {
            by_property.entry(&d.name).or_default().push((r, d));
        }
    }
    for d in &ir.decls {
        let Some(r) = recipe_of(d).filter(|r| !out(*r)) else {
            continue;
        };
        // Rules for the recipe's own elements only meet others where markup
        // puts both classes on one element.
        let own = |s: &Complex| owned(s, &|c| owners.get(c) == Some(&r));
        let selectors = &ir.rule_of(d).selectors;
        if selectors.as_ref().is_some_and(|l| l.iter().all(own)) {
            continue;
        }
        for (name, others) in &by_property {
            if overlap(&d.name, name) == Tri::No {
                continue;
            }
            for &(o, e) in others {
                if sets.find(o) != sets.find(r) && order_decides(ir, d, e) {
                    sets.join(o, r);
                }
            }
        }
    }

    let mut first: BTreeMap<usize, usize> = BTreeMap::new();
    for i in (0..model.recipes.len()).filter(|i| !out(*i)) {
        let name = |r: usize| &model.recipes[r].name;
        let entry = first.entry(sets.find(i)).or_insert(i);
        if name(i) < name(*entry) {
            *entry = i;
        }
    }
    (0..model.recipes.len())
        .map(|i| (!out(i)).then(|| first[&sets.find(i)]))
        .collect()
}

fn order_decides(ir: &Ir, a: &Decl, b: &Decl) -> bool {
    let c = ir.compete(a, b);
    c.together != Tri::No && !matches!(c.winner, Some((_, by)) if by != Criterion::Order)
}

/// Does the styled element certainly have one of these classes?
fn owned(s: &Complex, ours: &dyn Fn(&str) -> bool) -> bool {
    s.subject().iter().any(|x| match x {
        Simple::Class(c) => ours(c),
        Simple::Is(l) | Simple::Where(l) => !l.is_empty() && l.iter().all(|s| owned(s, ours)),
        _ => false,
    })
}

struct Sets(Vec<usize>);

impl Sets {
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a] = b;
    }
}

/// Things that would make the order of files matter after all.
pub fn obstacles(model: &Model, sources: &[Source], layer: &str, out: &mut Vec<Diagnostic>) {
    fn same_layer(
        items: &[Item],
        src: &str,
        inside: &str,
        layer: &str,
        hits: &mut Vec<At>,
        s: usize,
    ) {
        for item in items {
            let Item::At(r) = item else { continue };
            let mut name = inside.to_string();
            if r.name == "layer" && r.body.is_some() {
                if !name.is_empty() {
                    name.push('.');
                }
                name += &normalize(r.prelude.of(src));
                if name == layer {
                    hits.push(At {
                        source: s,
                        span: r.prelude,
                    });
                }
            }
            if r.name != "recipe" {
                same_layer(&r.items, src, &name, layer, hits, s);
            }
        }
    }
    let mut error = |at: At, message: String, help: &str| {
        out.push(
            Diagnostic::new("UB1401", Severity::Error, message, at.source, at.span).help(help),
        );
    };
    for at in &model.head {
        let text = at.span.of(&sources[at.source].text);
        if text
            .get(..7)
            .is_some_and(|t| t.eq_ignore_ascii_case("@import"))
        {
            let m = "with `split`, a stylesheet cannot be imported here".to_string();
            error(
                *at,
                m,
                "its layers would come before or after the recipes, depending on which file \
                 loads first; import it from the page or application instead",
            );
        }
    }
    for (i, s) in sources.iter().enumerate() {
        let mut hits = Vec::new();
        same_layer(&parse(&s.text).items, &s.text, "", layer, &mut hits, i);
        for at in hits {
            let m = format!("with `split`, other rules cannot be in the recipes' layer `{layer}`");
            error(at, m, "use another layer, or a sublayer of it");
        }
    }
}

/// Elements whose classes come from separate files that set the same thing.
pub fn check(c: &Compilation, files: &[Source], first: usize) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let Some(groups) = &c.groups else {
        return out;
    };
    let mut decls: HashMap<usize, Vec<&Decl>> = HashMap::new();
    for d in &c.ir.decls {
        if let Some(r) = c.origins.get(&d.span.start).and_then(|o| o.recipe) {
            decls.entry(r).or_default().push(d);
        }
    }
    for (i, file) in files.iter().enumerate() {
        for e in scan(&file.text, script(file)) {
            let mut parts: Vec<(usize, &str, _)> = Vec::new();
            for (class, span) in &e.classes {
                if let Some(r) = c.names.owner(class)
                    && !parts.iter().any(|p| p.1 == class)
                {
                    parts.push((r, class, *span));
                }
            }
            for (k, &(a, x, _)) in parts.iter().enumerate() {
                for &(b, y, span) in &parts[k + 1..] {
                    let roots = c.names.recipe_of(x).is_some() && c.names.recipe_of(y).is_some();
                    // Two recipes without `@compose` are UB4004 anyway.
                    if groups[a] == groups[b] || roots {
                        continue;
                    }
                    let of = |r: usize, class: &str| -> Vec<&Decl> {
                        let list = decls.get(&r).into_iter().flatten().copied();
                        list.filter(|d| applies(&c.ir, d, class, &e)).collect()
                    };
                    let (p, q) = (of(a, x), of(b, y));
                    let both: BTreeSet<&str> = p
                        .iter()
                        .flat_map(|d| q.iter().map(move |f| (*d, *f)))
                        .filter(|(d, f)| overlap(&d.name, &f.name) != Tri::No)
                        .filter(|(d, f)| d.value != f.value || d.name != f.name)
                        .filter(|(d, f)| order_decides(&c.ir, d, f))
                        .map(|(d, _)| d.name.as_str())
                        .collect();
                    if both.is_empty() {
                        continue;
                    }
                    let list: Vec<_> = both.iter().map(|p| format!("`{p}`")).collect();
                    let m = format!(
                        "`{x}` and `{y}` both set {}, but are in separate files",
                        list.join(", ")
                    );
                    out.push(
                        Diagnostic::new("UB4007", Severity::Warning, m, first + i, span)
                            .note("the file that loads last wins, which can differ between pages")
                            .help(
                                "set it in only one of them, or put one class on an inner element",
                            ),
                    );
                }
            }
        }
    }
    out
}

/// Can the declaration, by way of `class`, apply to this element?
fn applies(ir: &Ir, d: &Decl, class: &str, e: &Element) -> bool {
    let has = |c: &str| e.classes.iter().any(|x| x.0 == c);
    let Some(list) = &ir.rule_of(d).selectors else {
        return true;
    };
    list.iter()
        .any(|s| owned(s, &|c| c == class) && (e.dynamic || compound(s.subject(), &has) != Tri::No))
}

fn compound(c: &[Simple], has: &dyn Fn(&str) -> bool) -> Tri {
    c.iter().fold(Tri::Yes, |all, s| {
        all.and(match s {
            Simple::Class(c) if has(c) => Tri::Yes,
            Simple::Class(_) => Tri::No,
            Simple::Is(l) | Simple::Where(l) => any(l, has),
            Simple::Not(l) => match any(l, has) {
                Tri::Yes => Tri::No,
                Tri::No => Tri::Yes,
                t => t,
            },
            Simple::Universal => Tri::Yes,
            _ => Tri::Unknown,
        })
    })
}

fn any(list: &[Complex], has: &dyn Fn(&str) -> bool) -> Tri {
    list.iter().fold(Tri::No, |any, s| {
        let this = compound(s.subject(), has);
        any.or(if s.rest.is_empty() {
            this
        } else {
            this.and(Tri::Unknown)
        })
    })
}
