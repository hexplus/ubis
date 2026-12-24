//! What recipes and variants are called in markup, and the selectors that
//! recognize them. The only place that knows about naming.

use crate::Options;
use crate::model::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use ubis_analysis::{Diagnostic, Severity};
use ubis_cascade::selector::Exclusive;

/// Prefix of generated names, and of classes before recipes were named by
/// their plain class.
const LEGACY: &str = "ubis";

pub struct Names {
    namespace: Option<String>,
    legacy: bool,
    /// Every class that identifies a recipe or slot, legacy ones included.
    taken: BTreeSet<String>,
    /// The recipe each root class stands for.
    roots: HashMap<String, usize>,
    /// The recipe each root or slot class belongs to.
    owners: HashMap<String, usize>,
    /// Per recipe: values whose short form would be ambiguous, and why.
    ambiguous: Vec<BTreeMap<String, String>>,
}

impl Names {
    pub fn new(model: &Model, options: &Options) -> Names {
        let mut names = Names {
            namespace: options.namespace.clone(),
            legacy: options.legacy,
            taken: BTreeSet::new(),
            roots: HashMap::new(),
            owners: HashMap::new(),
            ambiguous: Vec::new(),
        };
        for (i, r) in model.recipes.iter().enumerate() {
            for class in names.classes(r) {
                names.roots.entry(class).or_insert(i);
            }
            for class in names.identities(r) {
                names.owners.entry(class).or_insert(i);
            }
        }
        names.taken = model
            .recipes
            .iter()
            .flat_map(|r| names.identities(r))
            .collect();
        for r in &model.recipes {
            let mut ambiguous = BTreeMap::new();
            for (i, a) in r.axes.iter().enumerate() {
                for v in &a.values {
                    if let Some(b) = r.axes[..i].iter().find(|b| b.values.contains(v)) {
                        let why = format!("both `{}` and `{}` have it", b.name, a.name);
                        ambiguous.insert(v.clone(), why);
                    } else if names.taken.contains(v) {
                        let why = "it is also the class of a recipe or slot";
                        ambiguous.insert(v.clone(), why.to_string());
                    }
                }
            }
            names.ambiguous.push(ambiguous);
        }
        names
    }

    /// Every class must identify one recipe or slot. Recipe names are unique,
    /// but the legacy class of one can be the current class of another.
    pub fn collisions(&self, model: &Model, out: &mut Vec<Diagnostic>) {
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (i, r) in model.recipes.iter().enumerate() {
            let mut reported = BTreeSet::new();
            for class in self.identities(r) {
                let owner = *seen.entry(class.clone()).or_insert(i);
                let first = &model.recipes[owner];
                if first.name == r.name || !reported.insert(owner) {
                    continue;
                }
                out.push(
                    Diagnostic::new(
                        "UB1110",
                        Severity::Error,
                        format!(
                            "the class `{class}` would select both `{}` and `{}`",
                            first.name, r.name
                        ),
                        r.at.source,
                        r.at.span,
                    )
                    .label(first.at.source, first.at.span, "the other recipe")
                    .note(format!(
                        "with legacy attributes, `{LEGACY}-<name>` also selects a recipe"
                    ))
                    .help("rename one of them, or turn legacy attributes off"),
                );
            }
        }
    }

    fn identities(&self, r: &Recipe) -> Vec<String> {
        let slots = r.slots.iter().flat_map(|s| self.slot_classes(r, s));
        self.classes(r).into_iter().chain(slots).collect()
    }

    /// Tell authors which modifiers must be written in full.
    pub fn report(&self, model: &Model, out: &mut Vec<Diagnostic>) {
        for (r, ambiguous) in model.recipes.iter().zip(&self.ambiguous) {
            for (value, why) in ambiguous {
                let axes: Vec<&Axis> = r.axes.iter().filter(|a| a.values.contains(value)).collect();
                let full: Vec<_> = axes
                    .iter()
                    .map(|a| format!("`{}`", qualified(&a.name, value)))
                    .collect();
                let at = axes[axes.len() - 1].at;
                out.push(
                    Diagnostic::new(
                        "UB1109",
                        Severity::Info,
                        format!("`{value}` is ambiguous in `{}`: {why}", r.name),
                        at.source,
                        at.span,
                    )
                    .help(format!("in markup, write {}", full.join(" or "))),
                );
            }
        }
    }

    /// The class that identifies a recipe.
    pub fn class(&self, r: &Recipe) -> String {
        match &self.namespace {
            Some(n) => format!("{n}-{}", r.name),
            None => r.name.clone(),
        }
    }

    pub fn slot_class(&self, r: &Recipe, s: &Slot) -> String {
        format!("{}__{}", self.class(r), s.name)
    }

    /// The recipe that a class on an element stands for.
    pub fn recipe_of(&self, class: &str) -> Option<usize> {
        self.roots.get(class).copied()
    }

    /// The recipe that a class belongs to, be it the root's or a slot's.
    pub fn owner(&self, class: &str) -> Option<usize> {
        self.owners.get(class).copied()
    }

    pub fn owners(&self) -> &HashMap<String, usize> {
        &self.owners
    }

    /// Classes under which a recipe is recognized; the first is current.
    pub fn classes(&self, r: &Recipe) -> Vec<String> {
        let mut out = vec![self.class(r)];
        let old = format!("{LEGACY}-{}", r.name);
        if self.legacy && out[0] != old {
            out.push(old);
        }
        out
    }

    pub fn slot_classes(&self, r: &Recipe, s: &Slot) -> Vec<String> {
        self.classes(r)
            .iter()
            .map(|c| format!("{c}__{}", s.name))
            .collect()
    }

    pub fn root(&self, r: &Recipe) -> String {
        either(&self.classes(r))
    }

    pub fn slot(&self, r: &Recipe, s: &Slot) -> String {
        either(&self.slot_classes(r, s))
    }

    /// A slot of a root for which `condition` holds. The condition concerns
    /// the nearest root: a card in a card follows its own modifiers. CSS has
    /// no selector for "nearest", so this tells roots that match from roots
    /// that do not. Where they alternate four times or more it gives no
    /// answer, and never a wrong one; [`Self::flag`] is for those. See
    /// docs/adr/0005.
    pub fn slot_when(&self, r: &Recipe, s: &Slot, condition: &str) -> String {
        let (slot, root) = (self.slot(r, s), self.root(r));
        if condition.is_empty() {
            return format!("{slot}:where({root} *)");
        }
        let yes = format!("{root}{condition}");
        let no = format!("{root}:not({condition})");
        format!(
            "{slot}:where({yes} *:not({yes} {no} *), {yes} {no} {yes} *:not({yes} {no} {yes} {no} *))"
        )
    }

    /// The custom property that tells the slots in a root whether the variant
    /// at this position applies to it. The number keeps names apart: only one
    /// recipe and position can give `--ubis-card-2-1`.
    pub fn flag(&self, r: &Recipe, variant: usize) -> String {
        format!("--{LEGACY}-{}-{}", escape(&self.class(r)), variant + 1)
    }

    /// Is the short form a modifier of this recipe?
    pub fn is_short(&self, recipe: usize, value: &str) -> bool {
        !self.ambiguous[recipe].contains_key(value)
    }

    /// Classes that select a value; the first is the one to recommend.
    pub fn modifiers(&self, recipe: usize, axis: &str, value: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.is_short(recipe, value) {
            out.push(value.to_string());
        }
        out.push(qualified(axis, value));
        out
    }

    /// What to write on an element that has the recipe and all it composes:
    /// short, unless one of them would read it as something else.
    pub fn modifier(&self, model: &Model, recipe: usize, axis: &str, value: &str) -> String {
        let clear = model.closure(recipe).into_iter().all(|r| {
            let owned = |a: &&Axis| a.values.iter().any(|v| v == value);
            let mut axes = model.recipes[r].axes.iter().filter(owned);
            self.is_short(r, value) && axes.all(|a| a.name == axis)
        });
        if clear {
            value.to_string()
        } else {
            qualified(axis, value)
        }
    }

    pub fn attribute(&self, axis: &str) -> Option<String> {
        self.legacy.then(|| format!("data-{LEGACY}-{axis}"))
    }

    /// The condition a variant places on its axis, as a selector suffix with
    /// no specificity.
    ///
    /// The default value is matched by excluding the others, so it applies
    /// both when it is named and when nothing is. In legacy mode a class on
    /// an axis makes the attribute for that axis irrelevant.
    pub fn condition(&self, recipe: usize, axis: &Axis, values: &[String]) -> String {
        let is_default = axis.default.as_ref().is_some_and(|d| values.contains(d));
        let class = |v: &String| {
            self.modifiers(recipe, &axis.name, v)
                .into_iter()
                .map(|c| format!(".{}", escape(&c)))
        };
        let list = |vs: &[&String]| {
            vs.iter()
                .flat_map(|v| class(v))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let all: Vec<&String> = axis.values.iter().collect();
        let (chosen, others): (Vec<&String>, Vec<&String>) =
            all.iter().partition(|v| values.contains(v));
        if is_default && others.is_empty() {
            return String::new();
        }
        let attrs = |vs: &[&String]| {
            let name = self.attribute(&axis.name).unwrap_or_default();
            vs.iter()
                .map(|v| format!("[{name}=\"{v}\"]"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match (is_default, self.legacy) {
            (false, false) => format!(":where({})", list(&chosen)),
            (true, false) => format!(":where(:not({}))", list(&others)),
            (false, true) => format!(
                ":where({}, :is({}):not({}))",
                list(&chosen),
                attrs(&chosen),
                list(&all)
            ),
            (true, true) => format!(
                ":where(:not({})):where({}, :not({}))",
                list(&others),
                list(&chosen),
                attrs(&others)
            ),
        }
    }

    /// One value per axis on an element that has this recipe and everything
    /// it composes. `ubis check` holds static markup to it.
    pub fn contract(&self, model: &Model, recipe: usize) -> Vec<Exclusive> {
        type Values<'m> = BTreeMap<&'m str, BTreeSet<String>>;
        let mut axes: BTreeMap<&str, (BTreeSet<String>, Values)> = BTreeMap::new();
        for r in model.closure(recipe) {
            for a in &model.recipes[r].axes {
                let entry = axes.entry(&a.name).or_default();
                entry.0.extend(self.classes(&model.recipes[r]));
                for v in &a.values {
                    let classes = self.modifiers(r, &a.name, v);
                    entry.1.entry(v).or_default().extend(classes);
                }
            }
        }
        axes.into_values()
            .map(|(owners, values)| Exclusive {
                owners,
                values: values.into_values().collect(),
            })
            .collect()
    }
}

pub fn qualified(axis: &str, value: &str) -> String {
    format!("{axis}:{value}")
}

fn either(classes: &[String]) -> String {
    let list: Vec<_> = classes.iter().map(|c| format!(".{}", escape(c))).collect();
    match &list[..] {
        [one] => one.clone(),
        _ => format!(":is({})", list.join(", ")),
    }
}

/// Write a name as a CSS identifier.
pub fn escape(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        let leading = i == 0 || (i == 1 && name.starts_with('-'));
        if c.is_control() || (c.is_ascii_digit() && leading) {
            out += &format!("\\{:x} ", c as u32);
        } else if c.is_ascii_alphanumeric()
            || !c.is_ascii()
            || c == '_'
            || (c == '-' && name.len() > 1)
        {
            out.push(c);
        } else {
            out.push('\\');
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_cascade::selector::Simple;
    use ubis_syntax::selector::parse_list;

    #[test]
    fn escaped_names_parse_back() {
        for name in [
            "danger",
            "tone:danger",
            "2",
            "-2x",
            "-",
            "a_b",
            "columns:12",
            "--x",
            "--space-1.5",
            "é\n\u{e}-2",
        ] {
            let css = format!(".{}", escape(name));
            let parsed = parse_list(&css, None).unwrap();
            assert_eq!(parsed[0].first, [Simple::Class(name.into())], "{css}");
        }
        assert_eq!(escape("tone:danger"), "tone\\:danger");
    }
}
