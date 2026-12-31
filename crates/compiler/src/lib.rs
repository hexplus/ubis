//! Compiles the `.ubis.css` extension to native CSS.
//!
//! `parse` turns syntax into a [`model::Model`], `check` validates contracts,
//! `emit` prints CSS, and `compose` analyses the printed CSS for competition
//! between composed recipes. `docs/language.md` is the specification.

mod check;
mod compose;
mod emit;
mod imports;
mod manifest;
mod markup;
mod model;
mod names;
mod parse;
mod prune;
mod split;
mod types;
mod urls;
#[cfg(test)]
mod values_tests;

pub use imports::{load as load_imports, target as import_target};
pub use markup::{Stylesheets, check as check_markup};
pub use model::{At, Axis, Model, Recipe, Slot, Token, Variant};
pub use names::{Names, escape, qualified};
pub use parse::DIRECTIVES;
pub use prune::{Kept, Prune, Pruned};
pub use split::check as check_split;
pub use types::{KINDS as TOKEN_TYPES, kinds as token_types};
pub use ubis_analysis::{Diagnostic, Severity, Source};
pub use ubis_markup::SUFFIXES as MARKUP;
pub use urls::{clean, relative};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use ubis_analysis::ir::Ir;
use ubis_analysis::{Severities, suppress};
use ubis_syntax::Span;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Prepended to recipe classes, as in `acme-button`. None by default.
    pub namespace: Option<String>,
    /// Also accept `class="ubis-button" data-ubis-tone="danger"`.
    pub legacy: bool,
    /// Wrap recipe output in this cascade layer. Off by default, because
    /// moving styles into a layer changes how they rank against others.
    pub layer: Option<String>,
    /// Where the CSS will be written; relative `url()`s are rebased to it.
    pub out_dir: Option<PathBuf>,
    /// For `explain` only: write the condition of a slot's variant as if the
    /// modifiers were on the slot, so that one element describes it all.
    pub flat_slots: bool,
    /// Leave out what these files cannot use.
    pub prune: Option<Prune>,
    /// Put recipes that do not depend on each other's order into separate
    /// files. Needs a layer, so that their order against other CSS is fixed.
    pub split: bool,
    /// What the project says about findings, by code.
    pub severity: Severities,
}

/// Where an emitted declaration came from.
#[derive(Clone, Debug)]
pub struct Origin {
    /// Recipe index in the model; `None` for tokens, themes and plain CSS.
    pub recipe: Option<usize>,
    /// In a slot of that recipe rather than on its root.
    pub slot: bool,
    pub source: usize,
    pub span: Span,
}

/// A stylesheet to write.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    /// Path in the output directory.
    pub path: String,
    pub css: String,
    /// Source map, version 3. The caller sets `file`.
    pub mappings: String,
    /// The `sources` of the map, as positions in the input.
    pub sources: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Artifacts {
    /// `ubis.css`, and with `split` one for each group of recipes.
    pub sheets: Vec<Sheet>,
    /// A module for each recipe that imports the group it is in.
    pub modules: Vec<(String, String)>,
    pub manifest: serde_json::Value,
    pub helper_js: String,
    pub helper_dts: String,
}

pub struct Compilation {
    pub model: Model,
    pub names: Names,
    pub diagnostics: Vec<Diagnostic>,
    /// How many findings comments leave out.
    pub ignored: usize,
    /// `None` when there are errors.
    pub artifacts: Option<Artifacts>,
    /// All of the CSS in one piece, whatever is left out or split.
    pub css: String,
    /// `css`, analyzed; its spans point into it.
    pub ir: Ir,
    /// Keyed by the offset of the declaration in `css`.
    pub origins: HashMap<usize, Origin>,
    /// Where in `css` the declarations are that [`Options::flat_slots`] does
    /// without. Those left are the same ones in the same order.
    pub extra: HashSet<usize>,
    /// With [`Options::prune`].
    pub pruned: Option<Pruned>,
    /// With [`Options::split`]: for each recipe the one its file is named
    /// after, unless it is left out.
    pub groups: Option<Vec<Option<usize>>>,
}

pub fn compile(sources: &[Source], options: &Options) -> Compilation {
    let mut diagnostics = Vec::new();
    imports::check(sources, &mut diagnostics);
    let mut model = parse::parse(sources, &mut diagnostics);
    check::check(&mut model, sources, &mut diagnostics);

    let failed = |d: &[Diagnostic]| d.iter().any(|d| d.severity == Severity::Error);
    let mut out = Compilation {
        names: Names::new(&model, options),
        model,
        diagnostics: Vec::new(),
        ignored: 0,
        artifacts: None,
        css: String::new(),
        ir: Ir::default(),
        origins: HashMap::new(),
        extra: HashSet::new(),
        pruned: None,
        groups: None,
    };
    out.names.collisions(&out.model, &mut diagnostics);
    let split = options.layer.as_deref().filter(|_| options.split);
    if let Some(layer) = split {
        split::obstacles(&out.model, sources, layer, &mut diagnostics);
    }
    if !failed(&diagnostics) {
        let names = &out.names;
        names.report(&out.model, &mut diagnostics);
        // Everything is analyzed, so that findings do not depend on usage.
        let mut whole = emit::emit(&out.model, names, sources, options, None, None);
        out.css = std::mem::take(&mut whole[0].sheet.css);
        out.origins = std::mem::take(&mut whole[0].origins);
        out.extra = std::mem::take(&mut whole[0].extra);
        let sheet = ubis_syntax::parse(&out.css);
        out.ir = ubis_analysis::ir::build(&[(&out.css, &sheet)]);
        compose::check(&out.model, names, &out.ir, &out.origins, &mut diagnostics);
        out.pruned = options
            .prune
            .as_ref()
            .map(|p| prune::analyze(&out.model, names, p));
        let pruned = out.pruned.as_ref();
        out.groups =
            split.map(|_| split::groups(&out.model, names.owners(), &out.ir, &out.origins, pruned));
        let groups = out.groups.as_deref();
        let sheets: Vec<Sheet> = if pruned.is_none() && groups.is_none() {
            vec![Sheet {
                css: out.css.clone(),
                ..whole.remove(0).sheet
            }]
        } else {
            let parts = emit::emit(&out.model, names, sources, options, pruned, groups);
            parts.into_iter().map(|p| p.sheet).collect()
        };
        let (manifest, helper_js, helper_dts) =
            manifest::build(&out.model, names, sources, options, groups);
        out.artifacts = Some(Artifacts {
            sheets,
            modules: manifest::modules(&out.model, groups),
            manifest,
            helper_js,
            helper_dts,
        });
    }
    let complete = out.artifacts.is_some();
    let levels = &options.severity;
    out.ignored = suppress::apply(&mut diagnostics, sources, 0, levels, true, complete);
    diagnostics.sort_by_key(|d| {
        (
            std::cmp::Reverse(d.severity),
            d.labels[0].source,
            d.labels[0].span.start,
        )
    });
    out.diagnostics = diagnostics;
    out
}

#[cfg(test)]
mod tests;
