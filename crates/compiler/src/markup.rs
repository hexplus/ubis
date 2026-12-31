//! Checks markup against the contracts of the recipes it uses.
//!
//! Only class strings written out in the source are read. An element is
//! looked at only when it carries a recipe class, and a class nobody knows is
//! reported only when it is nearly a modifier: projects are full of classes
//! that are none of our business.

use crate::check::distance;
use crate::model::*;
use crate::names::Names;
use std::collections::{BTreeMap, BTreeSet};
use ubis_analysis::{Diagnostic, Severity, Source};
use ubis_markup::{Class, Element, List, classes, scan, script};
use ubis_syntax::{Kind, Span, lex};

/// The stylesheets that apply to the markup. Classes they mention are not
/// misspellings.
pub struct Stylesheets<'a> {
    pub css: Vec<&'a str>,
    /// The author has listed all of them, so a class found in none of them
    /// is known to come from nowhere.
    pub complete: bool,
}

/// `first` is the position of `files[0]` in the caller's list of sources.
pub fn check(
    model: &Model,
    names: &Names,
    sheets: &Stylesheets,
    files: &[Source],
    first: usize,
) -> Vec<Diagnostic> {
    let mut known = BTreeSet::new();
    for css in &sheets.css {
        classes_in(css, &mut known);
    }
    for file in files.iter().filter(|f| !script(f)) {
        styles(&file.text).for_each(|css| classes_in(css, &mut known));
    }
    let mut out = Vec::new();
    for (i, file) in files.iter().enumerate() {
        // Where braces in a string are expressions.
        let braces = [".svelte", ".astro"].iter().any(|e| file.path.ends_with(e));
        for element in scan(&file.text, script(file)) {
            Checker {
                list: classes(&file.text, &element, braces),
                model,
                names,
                known: &known,
                complete: sheets.complete,
                source: first + i,
                element: &element,
            }
            .run(&mut out);
        }
    }
    out
}

/// Every `.name` in a stylesheet. Tokens rather than parsed selectors, so that
/// no selector is too unusual to be noticed.
fn classes_in(css: &str, out: &mut BTreeSet<String>) {
    for pair in lex(css).tokens.windows(2) {
        if let (Kind::Delim('.'), Kind::Ident(name)) = (&pair[0].kind, &pair[1].kind) {
            out.insert(name.clone());
        }
    }
}

/// Contents of the `<style>` elements in HTML and single-file components.
fn styles(src: &str) -> impl Iterator<Item = &str> {
    src.split("<style").skip(1).filter_map(|s| {
        let body = s.split("</style").next()?;
        body.split_once('>').map(|(_, css)| css)
    })
}

struct Checker<'a> {
    model: &'a Model,
    names: &'a Names,
    known: &'a BTreeSet<String>,
    complete: bool,
    source: usize,
    element: &'a Element,
    list: List,
}

impl Checker<'_> {
    fn finding(&self, code: &'static str, severity: Severity, m: String, span: Span) -> Diagnostic {
        Diagnostic::new(code, severity, m, self.source, span)
    }

    fn run(&self, out: &mut Vec<Diagnostic>) {
        let mut recipes: Vec<(usize, &Class)> = Vec::new();
        for class in &self.list.classes {
            if let Some(r) = self.names.recipe_of(&class.name)
                && !recipes.iter().any(|x| x.0 == r)
            {
                recipes.push((r, class));
            }
        }
        if recipes.is_empty() {
            return;
        }
        self.composition(&recipes, out);
        let chosen = self.modifiers(&recipes, out);
        self.attributes(&recipes, &chosen, out);
    }

    /// Several recipes on one element need a recipe that says how they meet.
    fn composition(&self, recipes: &[(usize, &Class)], out: &mut Vec<Diagnostic>) {
        let name = |r: usize| &self.model.recipes[r].name;
        for (k, &(a, first)) in recipes.iter().enumerate() {
            for &(b, class) in &recipes[k + 1..] {
                if class.excludes(first) {
                    continue;
                }
                let settled = recipes.iter().any(|&(r, _)| {
                    let all = self.model.closure(r);
                    all.contains(&a) && all.contains(&b)
                });
                if !settled {
                    let m = format!(
                        "`{}` and `{}` are combined without a rule",
                        name(a),
                        name(b)
                    );
                    out.push(
                        self.finding("UB4004", Severity::Warning, m, class.span)
                            .help(format!(
                                "add a recipe with `@compose {}, {};` and use it here too",
                                name(a),
                                name(b)
                            )),
                    );
                }
            }
        }
        // A binding may add the class, so only complete lists are judged.
        if self.element.dynamic {
            return;
        }
        for &(r, class) in recipes {
            let missing: Vec<_> = self
                .model
                .closure(r)
                .into_iter()
                .filter(|m| !recipes.iter().any(|x| x.0 == *m))
                .map(|m| self.names.class(&self.model.recipes[m]))
                .collect();
            if !missing.is_empty() {
                let m = format!("`{}` also needs `{}`", name(r), missing.join(" "));
                out.push(self.finding("UB4005", Severity::Warning, m, class.span));
            }
        }
    }

    /// Returns the value chosen for each axis.
    fn modifiers(
        &self,
        recipes: &[(usize, &Class)],
        out: &mut Vec<Diagnostic>,
    ) -> BTreeMap<String, String> {
        let mut vocabulary = BTreeSet::new();
        let mut chosen: BTreeMap<String, Vec<(String, &Class)>> = BTreeMap::new();
        for &(r, _) in recipes {
            for a in &self.model.recipes[r].axes {
                for v in &a.values {
                    vocabulary.extend(self.names.modifiers(r, &a.name, v));
                }
            }
        }
        for this in &self.list.classes {
            let (class, span) = (&this.name, &this.span);
            if self.names.recipe_of(class).is_some() {
                continue;
            }
            // Every (axis, value) this class stands for, by recipe.
            let mut axes: BTreeMap<&str, &str> = BTreeMap::new();
            let mut inert: Vec<&str> = Vec::new();
            for &(r, _) in recipes {
                for a in &self.model.recipes[r].axes {
                    for v in &a.values {
                        if self.names.modifiers(r, &a.name, v).contains(class) {
                            axes.insert(&a.name, v);
                        } else if v == class {
                            inert.push(&a.name);
                        }
                    }
                }
            }
            let full = |axes: &mut dyn Iterator<Item = &str>, value: &str| {
                axes.map(|a| format!("`{a}:{value}`"))
                    .collect::<Vec<_>>()
                    .join(" or ")
            };
            if axes.is_empty() {
                if !inert.is_empty() {
                    let m = format!("`{class}` is ambiguous here and has no effect");
                    let help = format!("write {}", full(&mut inert.into_iter(), class));
                    out.push(
                        self.finding("UB4003", Severity::Warning, m, *span)
                            .help(help),
                    );
                } else {
                    self.unknown(class, *span, recipes, &vocabulary, out);
                }
                continue;
            }
            if axes.len() > 1 {
                let list: Vec<_> = axes.keys().map(|a| format!("`{a}`")).collect();
                let m = format!("`{class}` selects {} at once", list.join(" and "));
                let help = format!("write {}", full(&mut axes.keys().copied(), class));
                out.push(
                    self.finding("UB4003", Severity::Warning, m, *span)
                        .help(help),
                );
            }
            for (axis, value) in axes {
                let before = chosen.entry(axis.to_string()).or_default();
                let rival = before
                    .iter()
                    .filter(|(old, c)| old != value && !c.excludes(this))
                    // One that is certainly there says more.
                    .max_by_key(|(_, c)| c.accompanies(this) || this.accompanies(c));
                if let Some((old, other)) = rival {
                    out.push(self.rivals(axis, (old, other), (value, this)));
                }
                before.push((value.to_string(), this));
            }
        }
        let certain = |list: Vec<(String, &Class)>| {
            let first = list.into_iter().find(|(_, c)| c.when.is_empty());
            first.map(|(v, _)| v)
        };
        chosen
            .into_iter()
            .filter_map(|(a, list)| Some((a, certain(list)?)))
            .collect()
    }

    /// Two values of one axis that can be on the element at once.
    fn rivals(&self, axis: &str, old: (&str, &Class), new: (&str, &Class)) -> Diagnostic {
        let m = format!("`{}` and `{}` are both values of `{axis}`", old.0, new.0);
        let certain = old.1.accompanies(new.1) || new.1.accompanies(old.1);
        let severity = if certain {
            Severity::Error
        } else {
            Severity::Info
        };
        let mut d = self
            .finding("UB4001", severity, m, new.1.span)
            .label(self.source, old.1.span, "the other one")
            .note("the order of classes in markup does not decide")
            .help("keep one of them");
        let when: Vec<String> = [old.1, new.1]
            .iter()
            .filter(|c| !c.when.is_empty())
            .map(|c| c.conditions())
            .collect();
        if certain {
            // The longer list of conditions has the other one in it.
            if let Some(w) = when.iter().max_by_key(|w| w.len()) {
                d = d.note(format!("whenever: {w}"));
            }
            return d;
        }
        d.possible().note(format!(
            "only if all of this can hold at once: {}",
            when.join(", ")
        ))
    }

    fn unknown(
        &self,
        class: &str,
        span: Span,
        recipes: &[(usize, &Class)],
        vocabulary: &BTreeSet<String>,
        out: &mut Vec<Diagnostic>,
    ) {
        if self.known.contains(class) {
            return;
        }
        // `size:huge`, where `size` is an axis of a recipe on this element.
        if let Some((axis, value)) = class.split_once(':')
            && let Some(a) = recipes
                .iter()
                .flat_map(|r| &self.model.recipes[r.0].axes)
                .find(|a| a.name == axis)
        {
            let m = format!("`{axis}` has no value `{value}`");
            let help = format!("use one of: {}", a.values.join(", "));
            out.push(
                self.finding("UB4002", Severity::Warning, m, span)
                    .help(help),
            );
            return;
        }
        // Short names are one letter away from everything.
        let limit = match class.len() {
            0..=3 => return,
            4..=7 => 1,
            _ => 2,
        };
        let near = vocabulary.iter().map(|v| (distance(class, v), v)).min();
        if let Some((d, v)) = near
            && d <= limit
        {
            if self.complete {
                let m = format!("`{class}` is not a modifier, and no stylesheet defines it");
                let help = format!(
                    "did you mean `{v}`? If not, add the stylesheet that has it to externalCss"
                );
                out.push(
                    self.finding("UB4002", Severity::Warning, m, span)
                        .help(help)
                        .typo(class, v),
                );
                return;
            }
            // It may as well be a class from a stylesheet we have not seen, so
            // this must not fail a build, not even a strict one.
            let m = format!("`{class}` is not a modifier here, but resembles one");
            let help = format!("did you mean `{v}`?");
            out.push(
                self.finding("UB4002", Severity::Info, m, span)
                    .possible()
                    .note("list your other stylesheets in externalCss to make this certain")
                    .help(help)
                    .typo(class, v),
            );
        }
    }

    fn attributes(
        &self,
        recipes: &[(usize, &Class)],
        chosen: &BTreeMap<String, String>,
        out: &mut Vec<Diagnostic>,
    ) {
        for (name, value, span) in &self.element.attrs {
            let Some(axis) = name.strip_prefix("data-ubis-") else {
                continue;
            };
            let owned = recipes
                .iter()
                .any(|r| self.model.recipes[r.0].axes.iter().any(|a| a.name == axis));
            if !owned {
                continue;
            }
            if self.names.attribute(axis).is_none() {
                let m = format!("`{name}` has no effect");
                out.push(
                    self.finding("UB4006", Severity::Warning, m, *span)
                        .help(format!(
                            "write the class `{value}`, or compile with legacyAttributes"
                        )),
                );
            } else if let Some(class) = chosen.get(axis).filter(|c| *c != value) {
                let m = format!("`{name}=\"{value}\"` is ignored: the class says `{class}`");
                out.push(
                    self.finding("UB4006", Severity::Warning, m, *span)
                        .help("remove the attribute"),
                );
            }
        }
    }
}
