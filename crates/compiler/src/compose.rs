//! The composition contract.
//!
//! When a recipe composes others, the order between it and them is declared.
//! The order between two of the composed recipes is only a by-product of the
//! list, so when both write the same property on the same element the author
//! has probably not decided who owns it. That is reported, unless the
//! composing recipe says `@override <property>` or sets the property itself.

use crate::Origin;
use crate::model::*;
use crate::names::Names;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use ubis_analysis::ir::{Decl, Ir};
use ubis_analysis::{Diagnostic, Severity};
use ubis_cascade::Tri;
use ubis_cascade::precedence::compare;
use ubis_cascade::property::{overlap, write_set};
use ubis_cascade::selector::{Complex, Exclusive, Simple};

pub fn check(
    model: &Model,
    names: &Names,
    ir: &Ir,
    origins: &HashMap<usize, Origin>,
    out: &mut Vec<Diagnostic>,
) {
    let mut by_recipe: Vec<Vec<&Decl>> = vec![Vec::new(); model.recipes.len()];
    for d in &ir.decls {
        // Slots are other elements than the one that recipes meet on.
        if let Some(o) = origins.get(&d.span.start)
            && let (Some(r), false) = (o.recipe, o.slot)
        {
            by_recipe[r].push(d);
        }
    }
    for (c, recipe) in model.recipes.iter().enumerate() {
        if recipe.compose.is_empty() {
            continue;
        }
        let members: Vec<usize> = model.closure(c).into_iter().filter(|m| *m != c).collect();
        shared_axes(model, c, &members, out);
        shared_modifiers(model, names, c, out);
        let contract = names.contract(model, c);
        let mut used = BTreeSet::new();
        for (k, &p) in members.iter().enumerate() {
            for &q in &members[k + 1..] {
                // Between these two the order was declared by one of them.
                if model.closure(p).contains(&q) || model.closure(q).contains(&p) {
                    continue;
                }
                let pair = Pair {
                    model,
                    ir,
                    origins,
                    c,
                    own: &by_recipe[c],
                    contract: &contract,
                };
                pair.check(&by_recipe[p], &by_recipe[q], (p, q), &mut used, out);
            }
        }
        for o in &recipe.overrides {
            if !used.contains(o.name.as_str()) {
                out.push(
                    Diagnostic::new(
                        "UB2103",
                        Severity::Warning,
                        format!("nothing composed here competes for `{}`", o.name),
                        o.at.source,
                        o.at.span,
                    )
                    .help("remove it from @override, or check the property name"),
                );
            }
        }
    }
}

/// Composed recipes read the same modifiers when their axes share a name.
fn shared_axes(model: &Model, c: usize, members: &[usize], out: &mut Vec<Diagnostic>) {
    let mut seen: BTreeMap<&str, (usize, &Axis)> = BTreeMap::new();
    for r in members.iter().copied().chain([c]) {
        for a in &model.recipes[r].axes {
            match seen.get(a.name.as_str()) {
                Some((o, b)) => {
                    let set = |x: &Axis| x.values.iter().cloned().collect::<BTreeSet<_>>();
                    if set(a) != set(b) || a.default != b.default {
                        let at = model.recipes[c].at;
                        out.push(
                            Diagnostic::new(
                                "UB1303",
                                Severity::Warning,
                                format!(
                                    "`{}` and `{}` share axis `{}` but disagree on its values or default",
                                    model.recipes[*o].name, model.recipes[r].name, a.name
                                ),
                                at.source,
                                at.span,
                            )
                            .label(b.at.source, b.at.span, "one definition")
                            .label(a.at.source, a.at.span, "the other")
                            .note("the same modifiers apply to both on the composed element"),
                        );
                    }
                }
                None => {
                    seen.insert(&a.name, (r, a));
                }
            }
        }
    }
}

/// One short modifier that different recipes read as different axes.
fn shared_modifiers(model: &Model, names: &Names, c: usize, out: &mut Vec<Diagnostic>) {
    let mut owners: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for r in model.closure(c) {
        for a in &model.recipes[r].axes {
            for v in a.values.iter().filter(|v| names.is_short(r, v)) {
                owners.entry(v).or_default().insert(&a.name);
            }
        }
    }
    for (value, axes) in owners.into_iter().filter(|o| o.1.len() > 1) {
        let full: Vec<_> = axes.iter().map(|a| format!("`{a}:{value}`")).collect();
        let at = model.recipes[c].at;
        out.push(
            Diagnostic::new(
                "UB1304",
                Severity::Info,
                format!(
                    "on `{}`, the modifier `{value}` means {}",
                    model.recipes[c].name,
                    full.join(" and ")
                ),
                at.source,
                at.span,
            )
            .help("in markup for this recipe, write the full form of the one you mean"),
        );
    }
}

struct Pair<'a> {
    model: &'a Model,
    ir: &'a Ir,
    origins: &'a HashMap<usize, Origin>,
    c: usize,
    own: &'a [&'a Decl],
    contract: &'a [Exclusive],
}

impl<'a> Pair<'a> {
    fn check(
        &self,
        left: &[&'a Decl],
        right: &[&'a Decl],
        (p, q): (usize, usize),
        used: &mut BTreeSet<&'a str>,
        out: &mut Vec<Diagnostic>,
    ) {
        // One finding per pair of property names; a proven one if there is.
        let mut found: BTreeMap<(&str, &str), (Tri, Diagnostic)> = BTreeMap::new();
        for a in left {
            for b in right {
                let writes = overlap(&a.name, &b.name);
                if writes == Tri::No
                    || (a.name == b.name && a.value == b.value && a.important == b.important)
                    || a.name.starts_with("--")
                {
                    continue;
                }
                let duel = self.ir.compete_given(a, b, self.contract);
                let sure = writes.and(duel.together);
                if sure == Tri::No {
                    continue;
                }
                let acknowledged: Vec<&str> = self.model.recipes[self.c]
                    .overrides
                    .iter()
                    .map(|o| o.name.as_str())
                    .filter(|o| overlap(o, &a.name) != Tri::No && overlap(o, &b.name) != Tri::No)
                    .collect();
                if !acknowledged.is_empty() {
                    used.extend(acknowledged);
                    continue;
                }
                if self.own.iter().any(|d| self.settles(d, a, b)) {
                    continue;
                }
                let key = (a.name.as_str(), b.name.as_str());
                if matches!(found.get(&key), Some((Tri::Yes, _)))
                    || (found.contains_key(&key) && sure != Tri::Yes)
                {
                    continue;
                }
                let (oa, ob) = (&self.origins[&a.span.start], &self.origins[&b.span.start]);
                let names = [&self.model.recipes[p].name, &self.model.recipes[q].name];
                let property = if a.name == b.name {
                    format!("`{}`", a.name)
                } else {
                    format!("`{}` and `{}`, which overlap", a.name, b.name)
                };
                let mut d = Diagnostic::new(
                    "UB2102",
                    Severity::Warning,
                    format!(
                        "undeclared competing writes in `{}`: `{}` and `{}` both set {property}",
                        self.model.recipes[self.c].name, names[0], names[1]
                    ),
                    oa.source,
                    oa.span,
                )
                .label(ob.source, ob.span, format!("also set by `{}`", names[1]));
                d.labels[0].text = format!("set by `{}`", names[0]);
                if sure != Tri::Yes {
                    d = d.possible();
                }
                if let Some(w) = &duel.witness {
                    d = d.note(format!("both apply to {w}"));
                }
                let conditions: BTreeSet<&str> = [a, b]
                    .iter()
                    .flat_map(|d| &self.ir.rule_of(d).conditions)
                    .map(|c| c.text.as_str())
                    .collect();
                for c in conditions {
                    d = d.note(format!("under {c}"));
                }
                d = match duel.winner {
                    Some((o, by)) => {
                        let win = names[usize::from(o == Ordering::Less)];
                        d.note(format!("`{win}` wins there, by {}", by.as_str()))
                    }
                    None => d.note("the winner depends on something outside the model"),
                };
                d = d.help(format!(
                    "write `@override {};` in `{}` to accept this, or set the property there",
                    b.name, self.model.recipes[self.c].name
                ));
                found.insert(key, (sure, d));
            }
        }
        out.extend(found.into_values().map(|f| f.1));
    }

    /// `d`, from the composing recipe, applies whenever the recipe is used
    /// and beats both, so their contest does not matter.
    fn settles(&self, d: &Decl, a: &Decl, b: &Decl) -> bool {
        let rule = self.ir.rule_of(d);
        let Some([selector]) = rule.selectors.as_deref() else {
            return false;
        };
        if !rule.conditions.is_empty() || !is_root(selector) {
            return false;
        }
        let (Some(own), Some(x), Some(y)) =
            (write_set(&d.name), write_set(&a.name), write_set(&b.name))
        else {
            return false;
        };
        let covered = x.iter().chain(&y).all(|p| own.contains(p));
        let beats = |other: &Decl| {
            self.ir.rule_of(other).selectors.iter().flatten().all(|s| {
                matches!(
                    compare(
                        &self.ir.precedence(d, selector),
                        &self.ir.precedence(other, s)
                    ),
                    Some((Ordering::Greater, _))
                )
            })
        };
        covered && beats(a) && beats(b)
    }
}

/// A recipe's own selector: its class, or in legacy mode either of its two.
fn is_root(s: &Complex) -> bool {
    s.rest.is_empty()
        && s.pseudo_element.is_none()
        && match &s.first[..] {
            [Simple::Class(_)] => true,
            [Simple::Is(l)] => l.iter().all(is_root),
            _ => false,
        }
}
