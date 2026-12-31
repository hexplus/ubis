//! Answers about one document. Everything here is a function of the text as
//! it is now and of the last compilation, which may be a little older.

use crate::shape::{around, call, class_string, classes, statement, word};
use std::collections::BTreeSet;
use std::path::PathBuf;
use ubis_analysis::Source;
use ubis_compiler::{
    At, Compilation, DIRECTIVES, Model, TOKEN_TYPES, Variant, import_target, qualified, token_types,
};
use ubis_syntax::{AtRule, Item, Span, parse};

pub struct View<'a> {
    pub sources: &'a [Source],
    pub compiled: &'a Compilation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Token,
    Color,
    Recipe,
    Slot,
    Axis,
    Value,
    Keyword,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub insert: String,
    pub kind: Kind,
    pub detail: String,
    /// The value, for tokens.
    pub text: String,
}

/// What a name in a document refers to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Subject {
    Directive(String),
    /// Position in the model.
    Token(usize),
    Recipe(usize),
    Slot(usize, String),
    Axis(usize, String),
    Value(usize, String, String),
    File(PathBuf),
}

impl View<'_> {
    fn model(&self) -> &Model {
        &self.compiled.model
    }

    fn text(&self, at: At) -> &str {
        at.span.of(&self.sources[at.source].text)
    }

    fn describe(&self, axis: &ubis_compiler::Axis, value: &str) -> &'static str {
        if axis.default.as_deref() == Some(value) {
            ", the default"
        } else {
            ""
        }
    }
}

// ---------------------------------------------------------------------------
// Completion
// ---------------------------------------------------------------------------

/// `None` when this is not ours to complete, but maybe ordinary CSS.
pub fn complete(v: &View, text: &str, at: usize, markup: bool) -> Option<Vec<Completion>> {
    if markup {
        complete_classes(v, text, at)
    } else {
        complete_css(v, text, at)
    }
}

fn plain(label: &str, kind: Kind, detail: String) -> Completion {
    Completion {
        label: label.into(),
        insert: label.into(),
        kind,
        detail,
        text: String::new(),
    }
}

fn complete_css(v: &View, text: &str, at: usize) -> Option<Vec<Completion>> {
    let s = statement(text, at);
    if call(s) == Some("var") {
        return Some(tokens(v));
    }
    if !s.starts_with('@') {
        return None;
    }
    let sheet = parse(text);
    // The statement being typed is not one of the rules around it.
    let start = s.as_ptr() as usize - text.as_ptr() as usize;
    let mut rules = around(&sheet.items, at);
    rules.retain(|r| r.span.start < start);
    let inside = |name: &str| rules.iter().any(|r| r.name == name);
    let recipe = rules
        .iter()
        .find(|r| r.name == "recipe")
        .and_then(|r| v.model().recipe(r.prelude.of(text)));

    let Some((directive, _)) = s[1..].split_once(|c: char| c.is_whitespace()) else {
        let allowed: &[&str] = if !inside("recipe") {
            &["recipe", "tokens", "theme"]
        } else if inside("slot") {
            &[]
        } else if inside("variant") {
            &["slot"]
        } else {
            &["axis", "variant", "slot", "compose", "override"]
        };
        // At the top, CSS has at-rules of its own and these are only added to
        // them. For the inside of a rule no editor's CSS support offers any.
        let nested: &[&str] = if inside("recipe") {
            &["media", "container", "supports"]
        } else {
            &[]
        };
        let list = allowed.iter().chain(nested).map(|d| {
            let mut c = plain(&format!("@{d}"), Kind::Keyword, about(d).into());
            c.insert = format!("@{d} ");
            c
        });
        return Some(list.collect());
    };
    let m = v.model();
    match directive {
        "tokens" => Some(
            TOKEN_TYPES
                .iter()
                .map(|t| plain(t, Kind::Keyword, "type of these tokens".into()))
                .collect(),
        ),
        "compose" => Some(
            m.recipes
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != recipe)
                .map(|(i, r)| plain(&r.name, Kind::Recipe, summary(v, i)))
                .collect(),
        ),
        "variant" => {
            let r = recipe?;
            let recipe = &m.recipes[r];
            if let Some(axis) = call(s) {
                let axis = recipe.axes.iter().find(|a| a.name == axis)?;
                let detail = |x: &str| format!("value of `{}`{}", axis.name, v.describe(axis, x));
                let list = axis.values.iter();
                return Some(list.map(|x| plain(x, Kind::Value, detail(x))).collect());
            }
            Some(
                recipe
                    .axes
                    .iter()
                    .filter(|a| !s.contains(&format!("{}(", a.name)))
                    .map(|a| plain(&a.name, Kind::Axis, a.values.join(", ")))
                    .collect(),
            )
        }
        "axis" if call(s) == Some("default") => {
            let values = s.split_once('(')?.1.split_once(')')?.0;
            let detail = "applies when no other value is given";
            Some(
                values
                    .split(',')
                    .map(|x| plain(x.trim(), Kind::Value, detail.into()))
                    .collect(),
            )
        }
        "slot" if inside("variant") => {
            let recipe = &m.recipes[recipe?];
            let detail = || format!("slot of `{}`", recipe.name);
            Some(
                recipe
                    .slots
                    .iter()
                    .map(|s| plain(&s.name, Kind::Slot, detail()))
                    .collect(),
            )
        }
        d if DIRECTIVES.contains(&d) => Some(Vec::new()),
        _ => None,
    }
}

fn tokens(v: &View) -> Vec<Completion> {
    let m = v.model();
    let kinds = token_types(&m.tokens, v.sources);
    let mut seen = BTreeSet::new();
    m.tokens
        .iter()
        .filter(|t| seen.insert(&t.name))
        .map(|t| {
            let kind = kinds.get(&t.name).copied().unwrap_or("other");
            let color = kind == "color";
            let value = v.text(t.value).to_string();
            Completion {
                detail: match kind {
                    "other" => value.clone(),
                    k => format!("{k}: {value}"),
                },
                text: value,
                ..plain(
                    &t.name,
                    if color { Kind::Color } else { Kind::Token },
                    String::new(),
                )
            }
        })
        .collect()
}

fn complete_classes(v: &View, text: &str, at: usize) -> Option<Vec<Completion>> {
    let string = class_string(text, at)?;
    let here = |s: Span| s.start <= at && at <= s.end;
    let others: Vec<&str> = classes(text, string)
        .into_iter()
        .filter(|(_, s)| !here(*s))
        .map(|c| c.0)
        .collect();
    let (m, names) = (v.model(), &v.compiled.names);
    let present: Vec<usize> = others.iter().filter_map(|c| names.recipe_of(c)).collect();
    let mut out = Vec::new();

    // Values of axes that have none yet.
    let mut offered = BTreeSet::new();
    for &r in &present {
        for a in m.all_axes(r) {
            let has = |x: &String| {
                let all = names.modifiers(r, &a.name, x);
                all.iter().any(|c| others.contains(&c.as_str()))
            };
            if a.values.iter().any(has) || !offered.insert(&a.name) {
                continue;
            }
            for x in &a.values {
                let detail = format!(
                    "`{}` of `{}`{}",
                    a.name,
                    m.recipes[r].name,
                    v.describe(a, x)
                );
                out.push(plain(
                    &names.modifier(m, r, &a.name, x),
                    Kind::Value,
                    detail,
                ));
            }
        }
    }
    for (i, r) in m.recipes.iter().enumerate() {
        if present.contains(&i) {
            continue;
        }
        let class = names.class(r);
        // The element needs the composed recipes' classes too.
        let all = m.closure(i).into_iter().map(|c| names.class(&m.recipes[c]));
        let missing: Vec<String> = all.filter(|c| !others.contains(&c.as_str())).collect();
        let mut c = plain(&class, Kind::Recipe, summary(v, i));
        c.insert = missing.join(" ");
        out.push(c);
        for s in &r.slots {
            let detail = format!("slot of `{}`", r.name);
            out.push(plain(&names.slot_class(r, s), Kind::Slot, detail));
        }
    }
    Some(out)
}

fn summary(v: &View, recipe: usize) -> String {
    let axes = v.model().all_axes(recipe);
    let list: Vec<_> = axes
        .iter()
        .map(|a| format!("{}: {}", a.name, a.values.join(" | ")))
        .collect();
    list.join("; ")
}

// ---------------------------------------------------------------------------
// What is this, and where does it come from?
// ---------------------------------------------------------------------------

fn subject(
    v: &View,
    text: &str,
    at: usize,
    markup: bool,
    dir: &std::path::Path,
) -> Option<(Subject, Span)> {
    let m = v.model();
    if markup {
        let string = class_string(text, at)?;
        let all = classes(text, string);
        let (class, span) = *all.iter().find(|(_, s)| s.start <= at && at <= s.end)?;
        let names = &v.compiled.names;
        if let Some(r) = names.recipe_of(class) {
            return Some((Subject::Recipe(r), span));
        }
        if let Some(r) = names.owner(class) {
            let slot = class.rsplit_once("__")?.1;
            return Some((Subject::Slot(r, slot.into()), span));
        }
        for r in all.iter().filter_map(|c| names.recipe_of(c.0)) {
            for a in &m.recipes[r].axes {
                for x in &a.values {
                    if names.modifiers(r, &a.name, x).iter().any(|c| c == class) {
                        return Some((Subject::Value(r, a.name.clone(), x.clone()), span));
                    }
                }
            }
        }
        return None;
    }

    let span = word(text, at);
    let name = span.of(text);
    let sheet = parse(text);
    let rules = around(&sheet.items, at);
    // The rule whose name or prelude the cursor is on.
    let own: Option<&AtRule> = rules.last().copied().filter(|r| {
        let end = r.body.map_or(r.span.end, |b| b.start);
        r.span.start <= at && at <= end
    });
    if let Some(r) = own
        && let Some((url, _)) = import_target(&sheet, r)
    {
        return Some((Subject::File(dir.join(url)), r.prelude));
    }
    if name.is_empty() {
        return None;
    }
    if name.starts_with("--") {
        let i = m.tokens.iter().position(|t| t.name == name)?;
        return Some((Subject::Token(i), span));
    }
    let before = &text[..span.start];
    if before.ends_with('@') {
        return DIRECTIVES
            .contains(&name)
            .then(|| (Subject::Directive(name.into()), span));
    }
    if before.ends_with('.') && own.is_none() {
        let names = &v.compiled.names;
        if let Some(r) = names.recipe_of(name) {
            return Some((Subject::Recipe(r), span));
        }
        let slot = name.rsplit_once("__")?.1;
        return Some((Subject::Slot(names.owner(name)?, slot.into()), span));
    }
    let own = own?;
    let enclosing = rules
        .iter()
        .find(|r| r.name == "recipe")
        .and_then(|r| m.recipe(r.prelude.of(text)));
    let found = match own.name.as_str() {
        "recipe" | "compose" => Subject::Recipe(m.recipe(name)?),
        "slot" => {
            let r = enclosing?;
            m.recipes[r].slots.iter().find(|s| s.name == name)?;
            Subject::Slot(r, name.into())
        }
        "axis" | "variant" => {
            let r = enclosing?;
            let axes = &m.recipes[r].axes;
            let called = |s: &str| call(s).map(str::to_string);
            match called(&text[own.prelude.start..span.start]) {
                None => {
                    axes.iter().find(|a| a.name == name)?;
                    Subject::Axis(r, name.into())
                }
                Some(mut axis) => {
                    if own.name == "axis" {
                        // Also for the value in `default(...)`.
                        axis = own.prelude.of(text).split('(').next()?.trim().into();
                    }
                    let a = axes.iter().find(|a| a.name == axis)?;
                    a.values.iter().find(|x| *x == name)?;
                    Subject::Value(r, axis, name.into())
                }
            }
        }
        _ => return None,
    };
    Some((found, span))
}

/// Variants for one value of one axis alone.
fn variants<'a>(m: &'a Model, r: usize, axis: &str, value: &str) -> Vec<&'a Variant> {
    let single = |v: &&Variant| matches!(&v.when[..], [(a, values)] if a == axis && values.iter().any(|x| x == value));
    m.recipes[r].variants.iter().filter(single).collect()
}

pub enum Target {
    At(At),
    File(PathBuf),
}

pub fn definition(
    v: &View,
    text: &str,
    at: usize,
    markup: bool,
    dir: &std::path::Path,
) -> Vec<Target> {
    let m = v.model();
    let Some((subject, _)) = subject(v, text, at, markup, dir) else {
        return Vec::new();
    };
    let axis = |r: usize, name: &str| m.recipes[r].axes.iter().find(|a| a.name == name);
    let ats: Vec<At> = match subject {
        Subject::Directive(_) => Vec::new(),
        Subject::File(p) => return vec![Target::File(p)],
        Subject::Token(i) => vec![m.tokens[i].at],
        Subject::Recipe(r) => vec![m.recipes[r].at],
        Subject::Slot(r, name) => {
            let slots = m.recipes[r].slots.iter();
            slots.filter(|s| s.name == name).map(|s| s.at).collect()
        }
        Subject::Axis(r, name) => axis(r, &name).map(|a| a.at).into_iter().collect(),
        Subject::Value(r, name, value) => {
            let found = variants(m, r, &name, &value);
            if found.is_empty() {
                axis(r, &name).map(|a| a.at).into_iter().collect()
            } else {
                found.iter().map(|v| v.at).collect()
            }
        }
    };
    ats.into_iter().map(Target::At).collect()
}

/// Markdown, and what it is about.
pub fn hover(v: &View, text: &str, at: usize, markup: bool) -> Option<(String, Span)> {
    let m = v.model();
    let (subject, span) = subject(v, text, at, markup, "".as_ref())?;
    let out = match subject {
        Subject::File(_) => return None,
        Subject::Directive(d) => format!("**@{d}**: {}", about(&d)),
        Subject::Token(i) => {
            let t = &m.tokens[i];
            let kind = token_types(&m.tokens, v.sources)[&t.name];
            let mut out = format!("**{}**", t.name);
            if kind != "other" {
                out += &format!(", a {kind}");
                if t.kind.is_none() {
                    out += " by its value";
                }
            }
            out += &format!("\n```css\n{}\n```", v.text(t.value));
            for theme in &m.themes {
                for x in theme.tokens.iter().filter(|x| x.name == t.name) {
                    out += &format!("\nIn theme `{}`: `{}`\n", theme.name, v.text(x.value));
                }
            }
            out
        }
        Subject::Recipe(r) => recipe_text(v, r),
        Subject::Slot(r, name) => {
            let r = &m.recipes[r];
            let s = r.slots.iter().find(|s| s.name == name)?;
            let class = v.compiled.names.slot_class(r, s);
            format!(
                "**{class}**: slot `{name}` of `{}`{}",
                r.name,
                block(v, &format!("@slot {name}"), &s.items, s.at)
            )
        }
        Subject::Axis(r, name) => {
            let a = m.recipes[r].axes.iter().find(|a| a.name == name)?;
            format!("**{name}** of `{}`: {}", m.recipes[r].name, values(a))
        }
        Subject::Value(r, axis, value) => {
            let recipe = &m.recipes[r];
            let a = recipe.axes.iter().find(|a| a.name == axis)?;
            let full = qualified(&axis, &value);
            let mut out = format!("**{full}** of `{}`{}", recipe.name, v.describe(a, &value));
            for x in variants(m, r, &axis, &value) {
                out += &block(v, &format!("@variant {}", v.text(x.at)), &x.items, x.at);
            }
            if !v.compiled.names.is_short(r, &value) {
                out += &format!("\n`{value}` alone is ambiguous; write `{full}`.\n");
            }
            out
        }
    };
    Some((out, span))
}

fn values(a: &ubis_compiler::Axis) -> String {
    let default = a.default.as_ref();
    let list: Vec<_> = a
        .values
        .iter()
        .map(|v| {
            if Some(v) == default {
                format!("`{v}` (default)")
            } else {
                format!("`{v}`")
            }
        })
        .collect();
    list.join(", ")
}

fn recipe_text(v: &View, r: usize) -> String {
    let (m, names) = (v.model(), &v.compiled.names);
    let recipe = &m.recipes[r];
    let mut out = format!("**{}**, a recipe\n", names.class(recipe));
    for a in m.all_axes(r) {
        out += &format!("\n- {}: {}", a.name, values(a));
    }
    if !recipe.slots.is_empty() {
        let list = recipe.slots.iter();
        let list: Vec<_> = list
            .map(|s| format!("`{}`", names.slot_class(recipe, s)))
            .collect();
        out += &format!("\n- slots: {}", list.join(", "));
    }
    let all: Vec<String> = m
        .closure(r)
        .into_iter()
        .map(|c| names.class(&m.recipes[c]))
        .collect();
    if all.len() > 1 {
        out += &format!("\n\nNeeds all of its classes: `{}`", all.join(" "));
    }
    out
}

/// The declarations of a block, as an example of what it does.
fn block(v: &View, head: &str, items: &[Item], at: At) -> String {
    let src = &v.sources[at.source].text;
    let own = items.iter().filter(|i| matches!(i, Item::Declaration(_)));
    let lines: Vec<_> = own
        .map(|i| i.span().of(src).trim_end_matches(';'))
        .collect();
    let more = if lines.len() > 12 || lines.len() < items.len() {
        "  /* ... */\n"
    } else {
        ""
    };
    let body: String = lines.iter().take(12).map(|l| format!("  {l};\n")).collect();
    format!("\n```css\n{head} {{\n{body}{more}}}\n```\n")
}

fn about(directive: &str) -> &'static str {
    match directive {
        "recipe" => "a component's styles; its name is the class",
        "axis" => "one thing to choose about a recipe, `@axis tone(plain, danger) default(plain);`",
        "variant" => "styles for a value of an axis, `@variant tone(danger) { ... }`",
        "slot" => "a part of the component with a class of its own",
        "compose" => "recipes whose classes the element also carries, `@compose button, card;`",
        "override" => "properties for which the order of composed recipes is intended",
        "tokens" => "design tokens, as custom properties on `:root`; a type may follow the name",
        "media" => "only on matching screens or devices",
        "container" => "only in a container of matching size or style",
        "supports" => "only in browsers that know a feature",
        "theme" => "other values for tokens, `@theme dark (prefers-color-scheme: dark) { ... }`",
        _ => "",
    }
}

// ---------------------------------------------------------------------------
// Outline
// ---------------------------------------------------------------------------

pub struct Symbol {
    pub name: String,
    pub detail: String,
    pub kind: Kind,
    pub span: Span,
    pub children: Vec<Symbol>,
}

pub fn symbols(text: &str) -> Vec<Symbol> {
    fn list(items: &[Item], text: &str) -> Vec<Symbol> {
        let mut out = Vec::new();
        for item in items {
            match item {
                Item::At(r) => {
                    let kind = match r.name.as_str() {
                        "recipe" => Kind::Recipe,
                        "slot" => Kind::Slot,
                        "axis" => Kind::Axis,
                        "variant" => Kind::Value,
                        "tokens" | "theme" => Kind::Keyword,
                        _ => continue,
                    };
                    let prelude = r.prelude.of(text);
                    out.push(Symbol {
                        // Must not be empty.
                        name: if prelude.is_empty() {
                            format!("@{}", r.name)
                        } else {
                            prelude.into()
                        },
                        detail: format!("@{}", r.name),
                        kind,
                        span: r.span,
                        children: list(&r.items, text),
                    });
                }
                Item::Declaration(d) if d.name.starts_with("--") => out.push(Symbol {
                    name: d.name.clone(),
                    detail: d.value.of(text).into(),
                    kind: Kind::Token,
                    span: d.span,
                    children: Vec::new(),
                }),
                _ => {}
            }
        }
        out
    }
    list(&parse(text).items, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use ubis_compiler::{Options, compile};

    const STYLES: &str = "@tokens color { --red: #f00; --bad: var(--red); } @tokens { --gap: 4px; } \
        @theme dark { --red: #800; } \
        @recipe btn { @axis tone(plain, danger) default(plain); @axis size(sm, lg); \
          @variant tone(danger) { color: var(--red); &:hover { top: 0 } } @variant size(sm, lg) {} } \
        @recipe card { @axis size(lg, xl); @slot head { top: 0 } @variant size(lg) { @slot head {} } \
          @variant size(xl) {} } \
        @recipe both { @compose btn, card; }";

    fn with<T>(f: impl Fn(&View) -> T) -> T {
        let sources = [Source {
            path: "a.ubis.css".into(),
            text: STYLES.into(),
        }];
        let compiled = compile(&sources, &Options::default());
        f(&View {
            sources: &sources,
            compiled: &compiled,
        })
    }

    /// Labels offered at `|`; "-" for none of our business.
    fn offered(text: &str, markup: bool) -> String {
        let at = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        with(|v| match complete(v, &text, at, markup) {
            None => "-".into(),
            Some(l) => l
                .iter()
                .map(|c| c.insert.trim_end())
                .collect::<Vec<_>>()
                .join(","),
        })
    }

    #[test]
    fn completion_in_styles() {
        for (text, want) in [
            (".x { color: var(--|", "--red,--bad,--gap"),
            (".x { color: var(|) }", "--red,--bad,--gap"),
            (".x { col|", "-"),
            ("@|", "@recipe,@tokens,@theme"),
            (
                "@recipe btn { @|",
                "@axis,@variant,@slot,@compose,@override,@media,@container,@supports",
            ),
            (
                "@recipe btn { top: 0; @va|r }",
                "@axis,@variant,@slot,@compose,@override,@media,@container,@supports",
            ),
            (
                "@recipe card { @variant size(lg) { @|",
                "@slot,@media,@container,@supports",
            ),
            ("@recipe btn { @variant | }", "tone,size"),
            ("@recipe btn { @variant tone(danger) |", "size"),
            ("@recipe btn { @variant tone(|) {} }", "plain,danger"),
            ("@recipe card { @variant size(lg) { @slot |", "head"),
            ("@recipe btn { @axis z(a, b) default(|", "a,b"),
            ("@recipe btn { @compose |", "card,both"),
            (
                "@tokens co|",
                "color,length,percentage,number,time,angle,flex",
            ),
            ("@recipe n|", ""),
            ("@media (|", "-"),
        ] {
            assert_eq!(offered(text, false), want, "{text}");
        }
    }

    #[test]
    fn completion_in_markup() {
        for (text, want) in [
            ("<b class=\"|\">", "btn,card,card__head,btn card both"),
            (
                "<b class=\"btn |\">",
                "plain,danger,sm,lg,card,card__head,card both",
            ),
            (
                "<b class=\"btn dan|\">",
                "plain,danger,sm,lg,card,card__head,card both",
            ),
            (
                "<b class=\"btn danger |\">",
                "sm,lg,card,card__head,card both",
            ),
            (
                "<b className={`btn ${x} |`}>",
                "plain,danger,sm,lg,card,card__head,card both",
            ),
            ("<b id=\"|\">", "-"),
        ] {
            assert_eq!(offered(text, true), want, "{text}");
        }
    }

    fn at_cursor(text: &str, markup: bool) -> (String, String) {
        let at = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        with(|v| {
            let said = hover(v, &text, at, markup).map_or(String::new(), |h| h.0);
            let to = definition(v, &text, at, markup, Path::new("d"));
            let to: Vec<String> = to
                .iter()
                .map(|t| match t {
                    Target::At(a) => v.text(*a).split(['{', ';', ':']).next().unwrap().into(),
                    Target::File(p) => p.to_string_lossy().replace('\\', "/"),
                })
                .collect();
            (said, to.join(" & "))
        })
    }

    #[test]
    fn hover_and_definition() {
        for (text, markup, says, goes) in [
            (".x { color: var(--r|ed) }", false, "#800", "--red"),
            (
                ".x { gap: var(--gap|) }",
                false,
                "a length by its value",
                "--gap",
            ),
            (
                "@recipe both { @compose b|tn; }",
                false,
                "`plain` (default)",
                "btn",
            ),
            (
                "@recipe btn { @variant to|ne(danger) {} }",
                false,
                "`danger`",
                "tone(plain, danger) default(plain)",
            ),
            (
                "@recipe btn { @variant tone(da|nger) {} }",
                false,
                "color: var(--red);\n  /*",
                "tone(danger)",
            ),
            (
                "@recipe btn { @axis tone(plain, danger) default(pl|ain); }",
                false,
                "the default",
                "tone(plain, danger) default(plain)",
            ),
            (
                "@recipe card { @variant size(lg) { @slot he|ad {} } }",
                false,
                "card__head",
                "head",
            ),
            ("@reci|pe btn {}", false, "its name is the class", ""),
            (".bt|n { top: 0 }", false, "a recipe", "btn"),
            ("@import '../x|.ubis.css';", false, "", "d/../x.ubis.css"),
            ("@recipe btn { col|or: red }", false, "", ""),
            ("<b class='bt|n danger'>", true, "a recipe", "btn"),
            (
                "<b class='btn dan|ger'>",
                true,
                "tone:danger",
                "tone(danger)",
            ),
            ("<b class='dan|ger'>", true, "", ""),
            ("<b class='card__he|ad'>", true, "slot `head`", "head"),
            ("<b class='bo|th'>", true, "`btn card both`", "both"),
        ] {
            let (said, went) = at_cursor(text, markup);
            assert!(
                said.contains(says) && said.is_empty() == says.is_empty(),
                "{text}\n{said}"
            );
            assert_eq!(went, goes, "{text}");
        }
    }

    #[test]
    fn outline() {
        let s =
            symbols("@tokens { --a: 1; } @recipe b { @axis t(x); @variant t(x) { top: 0 } } .c {}");
        let names: Vec<_> = s
            .iter()
            .map(|s| (s.name.as_str(), s.children.len()))
            .collect();
        assert_eq!(names, [("@tokens", 1), ("b", 2)]);
    }

    #[test]
    fn any_cursor_in_any_state_is_fine() {
        let markup = "<b class=\"btn é danger\" id='x'>class 🦀 {`btn ${x}`}</b>";
        with(|v| {
            for (text, is_markup) in [(STYLES, false), (markup, true), ("@é(\"🦀{", false)] {
                for (end, _) in text.char_indices().step_by(3) {
                    let t = &text[..end];
                    for (at, _) in t.char_indices().rev().take(12) {
                        complete(v, t, at, is_markup);
                        hover(v, t, at, is_markup);
                        definition(v, t, at, is_markup, Path::new(""));
                    }
                    symbols(t);
                }
            }
        });
    }
}
