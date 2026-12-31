use std::collections::HashMap;
use ubis_syntax::{Item, Span};

/// A position in one of the inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub source: usize,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Named {
    pub name: String,
    pub at: At,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub tokens: Vec<Token>,
    pub themes: Vec<Theme>,
    pub recipes: Vec<Recipe>,
    /// The first recipe of each name.
    pub by_name: HashMap<String, usize>,
    /// Recipe indices in emission order.
    pub order: Vec<usize>,
    /// The position of each recipe in `order`.
    pub rank: Vec<usize>,
    /// `@import`, `@namespace` and `@layer a, b;`, which must come first.
    pub head: Vec<At>,
    /// Everything else that is ordinary CSS, passed through.
    pub plain: Vec<At>,
    /// Custom properties set by plain CSS or inside recipes.
    pub local_vars: Vec<String>,
    /// Declarations, apart from tokens, that use custom properties.
    pub uses: Vec<Use>,
}

#[derive(Clone, Debug)]
pub struct Use {
    pub property: String,
    /// Those that are not inside another function.
    pub vars: Vec<String>,
    /// The value is one `var()` and nothing else.
    pub alone: bool,
    pub at: At,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub name: String,
    pub value: At,
    pub at: At,
    /// As declared with `@tokens color { ... }`.
    pub kind: Option<&'static str>,
    /// Custom properties the value refers to.
    pub refs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    pub at: At,
    /// Media query under which the theme is the default.
    pub media: Option<String>,
    pub tokens: Vec<Token>,
    /// Tokens that mention an overridden one. They must be declared again in
    /// the theme's scope: `var()` in an inherited custom property has already
    /// been substituted by the time a descendant sees it.
    pub dependents: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Recipe {
    pub name: String,
    pub at: At,
    pub axes: Vec<Axis>,
    pub compose: Vec<Named>,
    pub overrides: Vec<Named>,
    pub base: Vec<Item>,
    /// Single-axis variants in source order, then compound ones.
    pub variants: Vec<Variant>,
    pub slots: Vec<Slot>,
}

#[derive(Clone, Debug)]
pub struct Axis {
    pub name: String,
    pub at: At,
    pub values: Vec<String>,
    pub default: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub at: At,
    pub when: Vec<(String, Vec<String>)>,
    pub items: Vec<Item>,
    /// What the variant changes in the recipe's slots.
    pub slots: Vec<Slot>,
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub name: String,
    pub at: At,
    pub items: Vec<Item>,
}

impl Model {
    pub fn recipe(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }

    /// The recipe and everything it composes, in emission order.
    pub fn closure(&self, recipe: usize) -> Vec<usize> {
        let mut seen = vec![recipe];
        let mut i = 0;
        while i < seen.len() {
            for c in &self.recipes[seen[i]].compose {
                if let Some(r) = self.recipe(&c.name)
                    && !seen.contains(&r)
                {
                    seen.push(r);
                }
            }
            i += 1;
        }
        seen.sort_by_key(|r| self.rank[*r]);
        seen
    }

    /// Axes of the recipe and of what it composes; own axes take precedence.
    pub fn all_axes(&self, recipe: usize) -> Vec<&Axis> {
        let mut out: Vec<&Axis> = self.recipes[recipe].axes.iter().collect();
        for r in self.closure(recipe) {
            for a in &self.recipes[r].axes {
                if !out.iter().any(|o| o.name == a.name) {
                    out.push(a);
                }
            }
        }
        out
    }
}
