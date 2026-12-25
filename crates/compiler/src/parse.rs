//! Syntax tree to model. Reports malformed directives; what they refer to is
//! checked afterwards, when every file has been read.

use crate::imports;
use crate::model::*;
use crate::types::{self, KINDS};
use ubis_analysis::{Diagnostic, Severity, Source, check::syntax, ir::var_refs, validity};
use ubis_syntax::{AtRule, Declaration, Item, Kind, Sheet, Span, Token as Tok, parse as parse_css};

/// At-rules of the extension. Misplaced ones are reported here, not by the
/// later checks.
pub const DIRECTIVES: [&str; 8] = [
    "axis", "variant", "slot", "compose", "override", "recipe", "tokens", "theme",
];

pub fn parse(sources: &[Source], out: &mut Vec<Diagnostic>) -> Model {
    let mut model = Model::default();
    for (source, s) in sources.iter().enumerate() {
        let sheet = parse_css(&s.text);
        syntax(source, &sheet, out);
        // Recovering inside the extension would guess at intent.
        for d in out.iter_mut().filter(|d| d.labels[0].source == source) {
            d.severity = Severity::Error;
        }
        validity::check(source, &s.text, &sheet, &DIRECTIVES, out);
        File {
            source,
            src: &s.text,
            sheet: &sheet,
            out,
        }
        .top(&mut model);
    }
    for r in &mut model.recipes {
        r.variants.sort_by_key(|v| v.when.len() > 1);
    }
    model
}

struct File<'a> {
    source: usize,
    src: &'a str,
    sheet: &'a Sheet,
    out: &'a mut Vec<Diagnostic>,
}

pub fn valid_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn valid_value(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl File<'_> {
    fn at(&self, span: Span) -> At {
        At {
            source: self.source,
            span,
        }
    }

    fn error(&mut self, code: &'static str, span: Span, message: impl Into<String>) {
        self.out.push(Diagnostic::new(
            code,
            Severity::Error,
            message,
            self.source,
            span,
        ));
    }

    fn top(&mut self, model: &mut Model) {
        let mut body_started = false;
        let sheet = self.sheet;
        for item in &sheet.items {
            let Item::At(r) = item else {
                body_started = true;
                self.locals(item, model);
                if !matches!(item, Item::Invalid(_)) {
                    model.plain.push(self.at(item.span()));
                }
                continue;
            };
            let head = matches!(r.name.as_str(), "import" | "namespace" | "charset")
                || (r.name == "layer" && r.body.is_none());
            let ours = imports::target(sheet, r);
            match r.name.as_str() {
                "charset" => {} // output is always UTF-8
                "import" | "namespace" if body_started => {
                    let m = format!("@{} must come before other rules", r.name);
                    self.error("UB1101", r.span, m);
                }
                // The file it names is among the sources.
                "import" if ours.is_some() => {
                    if ours.is_some_and(|o| o.1) {
                        let m = "a .ubis.css file cannot be imported with conditions or a layer";
                        self.error("UB1108", r.span, m);
                    }
                }
                _ if head => model.head.push(self.at(r.span)),
                "tokens" => {
                    let tokens = self.tokens(r);
                    model.tokens.extend(tokens);
                }
                "theme" => self.theme(r, model),
                "recipe" => self.recipe(r, model),
                "axis" | "variant" | "slot" | "compose" | "override" => {
                    let m = format!("@{} is only valid inside @recipe", r.name);
                    self.error("UB1101", r.name_span, m);
                }
                _ => {
                    self.locals(item, model);
                    model.plain.push(self.at(r.span));
                }
            }
            body_started |= !head;
        }
    }

    /// Remember custom properties defined and used outside `@tokens`.
    fn locals(&self, item: &Item, model: &mut Model) {
        match item {
            Item::Declaration(d) if d.name.starts_with("--") => {
                model.local_vars.push(d.name.clone());
            }
            Item::Declaration(d) => {
                let (vars, alone) = types::top_vars(&self.sheet.tokens[d.value_tokens.clone()]);
                if !vars.is_empty() {
                    model.uses.push(Use {
                        property: d.name.clone(),
                        vars,
                        alone,
                        at: self.at(d.span),
                    });
                }
            }
            Item::Style(r) => r.items.iter().for_each(|i| self.locals(i, model)),
            Item::At(r) => {
                if r.name == "property" {
                    model.local_vars.push(r.prelude.of(self.src).to_string());
                }
                r.items.iter().for_each(|i| self.locals(i, model));
            }
            _ => {}
        }
    }

    /// The contents of `@tokens`, `@tokens color` or `@theme`.
    fn tokens(&mut self, r: &AtRule) -> Vec<Token> {
        let mut out = Vec::new();
        let mut kind = None;
        let prelude = r.prelude.of(self.src);
        if r.name == "tokens" && !prelude.is_empty() {
            kind = KINDS.iter().copied().find(|k| *k == prelude);
            if kind.is_none() {
                let m = format!("`{prelude}` is not a type; use one of {}", KINDS.join(", "));
                self.error("UB1101", r.prelude, m);
            }
        }
        for item in &r.items {
            match item {
                Item::Declaration(d) if d.name.starts_with("--") && !d.important => {
                    out.push(self.token(d, kind));
                }
                Item::Invalid(_) => {}
                other => self.error(
                    "UB1101",
                    other.span(),
                    format!(
                        "@{} may only contain custom properties without !important",
                        r.name
                    ),
                ),
            }
        }
        out
    }

    fn token(&self, d: &Declaration, kind: Option<&'static str>) -> Token {
        let refs = var_refs(&self.sheet.tokens[d.value_tokens.clone()]);
        Token {
            name: d.name.clone(),
            value: self.at(d.value),
            at: self.at(d.span),
            kind,
            refs: refs.into_iter().map(|v| v.name).collect(),
        }
    }

    /// `@theme name { ... }` or `@theme name (media-feature) { ... }`.
    fn theme(&mut self, r: &AtRule, model: &mut Model) {
        let toks = &self.sheet.tokens[r.prelude_tokens.clone()];
        let name = match toks.first().map(|t| &t.kind) {
            Some(Kind::Ident(n)) if valid_name(n) && r.body.is_some() => n.clone(),
            _ => {
                return self.error("UB1101", r.span, "expected `@theme name { ... }`");
            }
        };
        let rest = Span::new(toks[0].span.end, r.prelude.end)
            .of(self.src)
            .trim();
        if !rest.is_empty() && !rest.starts_with('(') {
            return self.error(
                "UB1101",
                r.prelude,
                "expected a media condition in parentheses",
            );
        }
        let tokens = self.tokens(r);
        model.themes.push(Theme {
            name,
            at: self.at(r.prelude),
            media: (!rest.is_empty()).then(|| rest.to_string()),
            tokens,
            dependents: Vec::new(),
        });
    }

    fn recipe(&mut self, r: &AtRule, model: &mut Model) {
        let name = r.prelude.of(self.src);
        if !valid_name(name) || r.body.is_none() {
            return self.error(
                "UB1101",
                r.span,
                "expected `@recipe name { ... }`, with a name in lower-case kebab-case",
            );
        }
        let mut recipe = Recipe {
            name: name.to_string(),
            at: self.at(r.prelude),
            axes: Vec::new(),
            compose: Vec::new(),
            overrides: Vec::new(),
            base: Vec::new(),
            variants: Vec::new(),
            slots: Vec::new(),
        };
        for item in &r.items {
            self.locals(item, model);
            let Item::At(d) = item else {
                recipe.base.push(item.clone());
                continue;
            };
            match d.name.as_str() {
                "axis" => self.axis(d, &mut recipe),
                "variant" => {
                    let when = self.calls(d);
                    if d.body.is_none() || when.is_empty() {
                        self.error("UB1101", d.span, "expected `@variant axis(value) { ... }`");
                        continue;
                    }
                    let mut variant = Variant {
                        at: self.at(d.prelude),
                        when,
                        items: Vec::new(),
                        slots: Vec::new(),
                    };
                    for item in &d.items {
                        match item {
                            Item::At(s) if s.name == "slot" => variant.slots.extend(self.slot(s)),
                            _ => {
                                self.no_directives(std::slice::from_ref(item), "@variant");
                                variant.items.push(item.clone());
                            }
                        }
                    }
                    recipe.variants.push(variant);
                }
                "slot" => recipe.slots.extend(self.slot(d)),
                "compose" | "override" => {
                    let names = self.names(d);
                    if d.name == "compose" {
                        recipe.compose.extend(names);
                    } else {
                        recipe.overrides.extend(names);
                    }
                }
                _ => {
                    self.no_directives(std::slice::from_ref(item), "@recipe");
                    recipe.base.push(item.clone());
                }
            }
        }
        model.recipes.push(recipe);
    }

    fn slot(&mut self, d: &AtRule) -> Option<Slot> {
        let name = d.prelude.of(self.src);
        if !valid_name(name) || d.body.is_none() {
            self.error("UB1101", d.span, "expected `@slot name { ... }`");
            return None;
        }
        self.no_directives(&d.items, "@slot");
        Some(Slot {
            name: name.to_string(),
            at: self.at(d.prelude),
            items: d.items.clone(),
        })
    }

    /// `@axis tone(a, b) default(a);`
    fn axis(&mut self, d: &AtRule, recipe: &mut Recipe) {
        let calls = self.calls(d);
        let (name, values, default) = match &calls[..] {
            [(n, v)] => (n, v, None),
            [(n, v), (k, def)] if k == "default" && def.len() == 1 => (n, v, Some(def[0].clone())),
            _ => {
                return self.error(
                    "UB1101",
                    d.span,
                    "expected `@axis name(value, ...) default(value);`",
                );
            }
        };
        if !valid_name(name) || values.is_empty() || d.body.is_some() {
            return self.error("UB1101", d.span, "axis names are lower-case kebab-case");
        }
        recipe.axes.push(Axis {
            name: name.clone(),
            at: self.at(d.prelude),
            values: values.clone(),
            default,
        });
    }

    /// `name(arg, ...) name(arg, ...)`; empty on malformed input.
    fn calls(&mut self, d: &AtRule) -> Vec<(String, Vec<String>)> {
        let toks: Vec<&Tok> = self.sheet.tokens[d.prelude_tokens.clone()]
            .iter()
            .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
            .collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < toks.len() {
            let Kind::Function(name) = &toks[i].kind else {
                return Vec::new();
            };
            let Some(len) = toks[i..].iter().position(|t| t.kind == Kind::Close(')')) else {
                return Vec::new();
            };
            let close = i + len;
            let inner = Span::new(toks[i].span.end, toks[close].span.start);
            let args: Vec<String> = inner
                .of(self.src)
                .split(',')
                .map(|a| a.trim().to_string())
                .collect();
            if !args.iter().all(|a| valid_value(a)) {
                return Vec::new();
            }
            out.push((name.clone(), args));
            i = close + 1;
        }
        out
    }

    /// `a, b, c`
    fn names(&mut self, d: &AtRule) -> Vec<Named> {
        let toks = &self.sheet.tokens[d.prelude_tokens.clone()];
        let mut out = Vec::new();
        for t in toks {
            match &t.kind {
                Kind::Ident(n) => out.push(Named {
                    name: n.clone(),
                    at: self.at(t.span),
                }),
                Kind::Comma | Kind::Whitespace | Kind::Comment => {}
                _ => {
                    self.error("UB1101", t.span, format!("unexpected token in @{}", d.name));
                    return Vec::new();
                }
            }
        }
        if out.is_empty() || d.body.is_some() {
            self.error(
                "UB1101",
                d.span,
                format!("expected `@{} name, ...;`", d.name),
            );
        }
        out
    }

    /// Directives do not nest; say so instead of emitting them as CSS.
    fn no_directives(&mut self, items: &[Item], inside: &str) {
        for item in items {
            match item {
                Item::At(r) => {
                    if DIRECTIVES.contains(&r.name.as_str()) {
                        let mut m = format!("@{} cannot be nested here, inside {inside}", r.name);
                        if (r.name.as_str(), inside) == ("variant", "@slot") {
                            m += "; put the @slot inside the @variant instead";
                        }
                        self.error("UB1108", r.name_span, m);
                    }
                    self.no_directives(&r.items, inside);
                }
                Item::Style(r) => self.no_directives(&r.items, inside),
                _ => {}
            }
        }
    }
}
