//! Which recipes and variants a project cannot use.
//!
//! The author declares, by asking for this, that class names come from the
//! scanned files and nowhere else. Even then something is left out only when
//! two things hold. Its name must not occur in the files at all, not even
//! letter by letter in another role. And no element may get the recipe's
//! modifiers in a way that cannot be read, because names can also arrive as
//! data. What cannot be read is kept.

use crate::markup::{Element, attributes, literal, scan, script, skip_space, tag};
use crate::model::*;
use crate::names::Names;
use crate::values::{Read, Values};
use std::cell::Cell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use ubis_analysis::Source;
use ubis_syntax::{Span, locate};

/// The scanned files, and what to keep in any case.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prune {
    pub files: Vec<Source>,
    /// As in markup, `button danger`; `button *` is every variant.
    pub keep: Vec<String>,
}

/// What is left out, and what is not although its name does not occur.
#[derive(Clone, Debug, Default)]
pub struct Pruned {
    pub recipes: BTreeSet<usize>,
    /// Recipe, axis, value.
    pub values: BTreeSet<(usize, String, String)>,
    pub kept: Vec<Kept>,
    /// Words in `keep` that name nothing.
    pub unknown: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// `None`: everything is kept.
    pub recipe: Option<usize>,
    pub axis: Option<String>,
    pub path: String,
    pub line: usize,
    pub why: &'static str,
}

impl Pruned {
    /// Can the variant apply at all?
    pub fn reachable(&self, recipe: usize, v: &Variant) -> bool {
        v.when.iter().all(|(axis, values)| {
            values
                .iter()
                .any(|v| !self.values.contains(&(recipe, axis.clone(), v.clone())))
        })
    }
}

pub fn analyze(model: &Model, names: &Names, prune: &Prune) -> Pruned {
    let mut out = Pruned::default();
    let mut runs: HashSet<String> = HashSet::new();
    for f in &prune.files {
        runs.extend(letters(&f.text).map(str::to_lowercase));
    }
    let mut found = Findings {
        makers: makers(&prune.files),
        tags_read: prune.files.iter().any(|f| reads_tags(&f.text)),
        ..Findings::default()
    };
    let values = Values::new(&prune.files);
    for (i, f) in prune.files.iter().enumerate() {
        found.file(model, names, &values, i, f);
    }
    for (file, finding) in std::mem::take(&mut found.passed) {
        let near = |c: char| c.is_whitespace() || "\"'`{}".contains(c);
        for word in prune.files[file].text.split(near) {
            let recipe = names.recipe_of(word).or_else(|| model.recipe(word));
            for m in recipe.map_or(Vec::new(), |r| model.closure(r)) {
                found.recipes.entry(m).or_insert_with(|| finding.clone());
            }
        }
    }
    if found.nothing {
        // What `on && "a"` is, as a string, if not that. It may be a value.
        runs.extend(["false", "true", "undefined", "null", "nan"].map(str::to_string));
    }
    // Digits do not count, because they are often computed: `h${level}`. Nor
    // does case, because of `status.toLowerCase()`.
    let occurs = |name: &str| letters(name).all(|l| runs.contains(&l.to_lowercase()));
    let kept = |f: &Finding, recipe, axis: Option<&str>| Kept {
        recipe,
        axis: axis.map(str::to_string),
        path: f.path.clone(),
        line: f.line,
        why: f.why,
    };
    // A string that replaces all classes has the recipe's name in it, so the
    // place that names the recipe is what has to be readable. That fails when
    // the string is made from the classes an element already has.
    if found.reads {
        found.anything = found.anything.or(found.replaces.take());
    }
    if let Some(f) = &found.anything {
        out.kept.push(kept(f, None, None));
    }

    // Recipes and values that the author asks for.
    let mut asked: BTreeSet<usize> = BTreeSet::new();
    let mut asked_values: BTreeSet<(usize, String)> = BTreeSet::new();
    let mut asked_all: BTreeSet<usize> = BTreeSet::new();
    for entry in &prune.keep {
        let mut members: BTreeSet<usize> = BTreeSet::new();
        for word in entry.split_whitespace() {
            if let Some(r) = names.recipe_of(word).or_else(|| model.recipe(word)) {
                members.extend(model.closure(r));
                continue;
            }
            let value = word.split_once(':').map_or(word, |w| w.1);
            let axis = word.split_once(':').map(|w| w.0);
            let mut hit = word == "*" && !members.is_empty();
            if word == "*" {
                asked_all.extend(&members);
            }
            for &r in &members {
                for a in &model.recipes[r].axes {
                    if axis.is_none_or(|x| x == a.name) && a.values.iter().any(|v| v == value) {
                        asked_values.insert((r, format!("{}:{value}", a.name)));
                        hit = true;
                    }
                }
            }
            if !hit {
                out.unknown.push(word.to_string());
            }
        }
        asked.extend(members);
    }
    if found.anything.is_some() {
        return out;
    }

    let mut used = asked;
    for (i, r) in model.recipes.iter().enumerate() {
        if occurs(&r.name) {
            // Markup made with `classes()` does not name the composed ones.
            used.extend(model.closure(i));
        }
    }
    for (i, r) in model.recipes.iter().enumerate() {
        if !used.contains(&i) {
            out.recipes.insert(i);
            continue;
        }
        for a in &r.axes {
            let unused: Vec<&String> = a
                .values
                .iter()
                .filter(|v| {
                    a.default.as_ref() != Some(v)
                        && !occurs(v)
                        && !asked_all.contains(&i)
                        && !asked_values.contains(&(i, format!("{}:{v}", a.name)))
                })
                .collect();
            if unused.is_empty() {
                continue;
            }
            let whole = found.recipes.get(&i).map(|f| (f, None));
            let one = found.axes.get(&(i, a.name.clone()));
            match whole.or(one.map(|f| (f, Some(a.name.as_str())))) {
                Some((f, axis)) => {
                    let k = kept(f, Some(i), axis);
                    if !out.kept.contains(&k) {
                        out.kept.push(k);
                    }
                }
                None => out
                    .values
                    .extend(unused.into_iter().map(|v| (i, a.name.clone(), v.clone()))),
            }
        }
    }
    out
}

fn letters(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
}

#[derive(Clone, Debug)]
struct Finding {
    path: String,
    line: usize,
    why: &'static str,
}

/// Where class names may come from something that cannot be read. The first
/// place for each.
#[derive(Default)]
struct Findings {
    anything: Option<Finding>,
    /// Sets all classes of an element from a variable.
    replaces: Option<Finding>,
    /// Asks an element for its classes.
    reads: bool,
    recipes: BTreeMap<usize, Finding>,
    axes: BTreeMap<(usize, String), Finding>,
    /// For each file, functions whose first argument is the name of a tag.
    makers: HashMap<String, BTreeSet<String>>,
    /// The name of a tag may end up as a class after all.
    tags_read: bool,
    /// Some value may be `false`, `undefined` or the like.
    nothing: bool,
    /// Files whose elements get classes that cannot be read from elsewhere.
    passed: BTreeMap<usize, Finding>,
}

impl Findings {
    fn file(&mut self, model: &Model, names: &Names, values: &Values, index: usize, f: &Source) {
        if f.path.ends_with(".css") {
            return; // gives no element a class
        }
        let src = &f.text;
        let at = |i: usize, why| Finding {
            path: f.path.clone(),
            line: locate(src, i).0,
            why,
        };
        let run = runtime_classes(src, values, index);
        let why = "sets classes that cannot be read";
        if self.anything.is_none() {
            self.anything = run.adds.map(|i| at(i, why));
        }
        if self.replaces.is_none() {
            self.replaces = run.replaces.map(|i| at(i, why));
        }
        self.reads |= run.reads;
        self.nothing |= run.nothing;

        // `<template lang="pug">` is another language.
        let pug = f.path.ends_with(".vue")
            && src.match_indices("<template").any(|(i, _)| {
                let tag = src[i..].split('>').next().unwrap_or("");
                tag.contains("lang=") && !tag.contains("html")
            });
        let markup = !pug && crate::markup::SUFFIXES.iter().any(|e| f.path.ends_with(e));
        let html = [".html", ".htm"].iter().any(|e| f.path.ends_with(e));
        // Start of names that are understood where they stand.
        let mut clear: HashSet<usize> = HashSet::new();
        if markup {
            // Expressions that are read where they are used.
            let mut reads: Vec<(usize, Span, Read)> = Vec::new();
            let vue = f.path.ends_with(".vue");
            for mut e in scan(src, script(f)) {
                // `<my-button>`, and `<btn>` if there is one.
                let name = e.name.of(src);
                e.native &= !(vue && (name == "component" || values.is_component(index, name)));
                let from = reads.len();
                for (span, lists) in &e.bound {
                    match values.read(index, *span, *lists) {
                        Some(read) => reads.push((index, *span, read)),
                        None => e.unread = true,
                    }
                }
                for span in &e.mixed {
                    let svelte = f.path.ends_with(".svelte");
                    match values.read_mixed(index, *span).filter(|_| svelte) {
                        Some(read) => reads.push((index, *span, read)),
                        None => e.unread = true,
                    }
                }
                for span in &e.spreads {
                    match values.read_attributes(index, *span) {
                        Some(read) => reads.push((index, *span, read)),
                        None => e.unread = true,
                    }
                }
                if e.unread && !e.native {
                    let line = || at(e.name.start, "passes on classes that cannot be read");
                    self.passed(values, index, src, &e, line);
                }
                let own = reads[from..].iter().flat_map(|r| &r.2.strings);
                let own = own.filter(|s| s.0 == index).flat_map(|s| starts(src, s.1));
                let own: Vec<(&str, usize)> = own.collect();
                let written = e.classes.iter().chain(&e.toggled);
                let written = written.map(|(c, span)| (c.as_str(), span.start));
                for (class, start) in written.clone().chain(own) {
                    let Some(r) = names.recipe_of(class) else {
                        continue;
                    };
                    if e.unread || !e.native {
                        let why = if e.unread {
                            "adds classes that cannot be read"
                        } else {
                            "passes the class on to something else"
                        };
                        self.recipes.entry(r).or_insert_with(|| at(start, why));
                    }
                }
                clear.extend(written.map(|w| w.1));
            }
            reads.extend(replacing(src, values, index));
            for (file, start, end) in values.confined(&reads) {
                if file == index {
                    clear.extend(starts(src, Span::new(start, end)).map(|s| s.1));
                }
            }
            self.nothing |= reads.iter().any(|r| r.2.nothing);
            for (i, call) in helper_calls(src, values, index) {
                self.nothing |= call.nothing;
                let Some(r) = model.recipe(call.name.of(src)) else {
                    continue;
                };
                clear.insert(call.name.start);
                for m in model.closure(r) {
                    if call.joined {
                        self.recipes
                            .entry(m)
                            .or_insert_with(|| at(i, "adds classes that cannot be read"));
                    }
                    for axis in &call.unknown {
                        if model.recipes[m].axes.iter().any(|a| a.name == *axis) {
                            self.axes
                                .entry((m, axis.clone()))
                                .or_insert_with(|| at(i, "chooses the value at runtime"));
                        }
                    }
                }
            }
        }
        // Any other mention may be the start of a class string.
        let near = |c: char| c.is_whitespace() || "\"'`{}".contains(c);
        let far = |c: char| !(c.is_alphanumeric() || c == '-' || c == '_');
        let labels = labels(src);
        let parts: Vec<(usize, &str)> = if html {
            tags(src)
        } else {
            vec![(0, src.as_str())]
        };
        for (start, part) in parts {
            for word in part.split(|c| if markup { near(c) } else { far(c) }) {
                let Some(r) = names.recipe_of(word).or_else(|| model.recipe(word)) else {
                    continue;
                };
                let i = start + (word.as_ptr() as usize - part.as_ptr() as usize);
                let before = src[..i].trim_end_matches(['"', '\'']);
                let harmless = ["type=", "role=", "Recipes["]
                    .iter()
                    .any(|h| before.len() < i && before.ends_with(h))
                    // A variable of that name, not the class.
                    || src[i + word.len()..].trim_start().starts_with('=')
                    || in_label(&labels, i)
                    || self.names_tag(&f.path, src, i, word.len());
                if !clear.contains(&i) && !harmless {
                    for m in model.closure(r) {
                        self.recipes.entry(m).or_insert_with(|| {
                            at(i, "mentions the recipe where classes may be added")
                        });
                    }
                }
            }
        }
    }
}

impl Findings {
    /// A component gets classes that cannot be read. In Vue they end up on the
    /// element that it consists of, and next to those that this one has.
    fn passed(
        &mut self,
        values: &Values,
        file: usize,
        src: &str,
        e: &Element,
        line: impl Fn() -> Finding,
    ) {
        let name = e.name.of(src);
        let vue = values.path(file).ends_with(".vue");
        // Some components of packages put their classes on what is inside.
        let slot = name.ends_with("Slot")
            || attributes(src, e.name.start).is_some_and(|t| {
                t.attrs
                    .iter()
                    .any(|a| ["asChild", "as-child"].contains(&a.name.of(src)))
            });
        if e.name.start == e.name.end || !(vue || slot) {
            return;
        }
        if vue && name.eq_ignore_ascii_case("component") {
            // It can be any.
            self.anything.get_or_insert_with(line);
            return;
        }
        let mut open = match vue && !slot {
            true => values.components(file, name),
            false => Vec::new(),
        };
        if open.is_empty() {
            open.push(file);
        }
        while let Some(f) = open.pop() {
            // With everything that can be reached from it.
            if let Entry::Vacant(new) = self.passed.entry(f) {
                new.insert(line());
                for tag in values.tags(f) {
                    if tag.contains(|c: char| c.is_uppercase() || c == '-') {
                        open.extend(values.components(f, tag));
                    }
                }
            }
        }
    }

    /// Is this word all of a string that is the name of a tag, not a class?
    /// As in `createElement("button")` and `closest("button")`.
    fn names_tag(&self, path: &str, src: &str, i: usize, len: usize) -> bool {
        let b = src.as_bytes();
        let quote = i.checked_sub(1).map(|q| b[q]);
        if self.tags_read
            || !matches!(quote, Some(b'"' | b'\'' | b'`'))
            || b.get(i + len) != quote.as_ref()
        {
            return false;
        }
        let Some(before) = src[..i - 1].trim_end().strip_suffix('(') else {
            return false;
        };
        let name = &before[before.trim_end_matches(name_char).len()..];
        let method = before[..before.len() - name.len()].ends_with('.');
        if method {
            return TAG_METHODS.contains(&name);
        }
        self.makers.get(path).is_some_and(|m| m.contains(name))
    }
}

const TAG_METHODS: [&str; 6] = [
    "createElement",
    "closest",
    "matches",
    "querySelector",
    "querySelectorAll",
    "getElementsByTagName",
];

/// Texts for screen readers: `aria-label="…"`, `"aria-label": "…"` and
/// `setAttribute("aria-label", "…")`. Never classes, though they often have
/// words in them that are names of recipes. In order.
fn labels(src: &str) -> Vec<Range<usize>> {
    let b = src.as_bytes();
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, name) in ["aria-label", "aria-description", "aria-valuetext"]
        .iter()
        .flat_map(|n| src.match_indices(n))
    {
        let mut at = i + name.len();
        let quoted = i > 0 && matches!(b[i - 1], b'"' | b'\'') && b.get(at) == Some(&b[i - 1]);
        at = skip_space(b, at + usize::from(quoted));
        match (b.get(at), quoted) {
            (Some(b':' | b','), true) => at = skip_space(b, at + 1),
            (Some(b'='), false) => {
                at = skip_space(b, at + 1);
                if b.get(at) == Some(&b'{') {
                    at = skip_space(b, at + 1);
                }
            }
            _ => continue,
        }
        if let Some(end) = string_end(b, at) {
            out.push(at..end);
        }
    }
    out.sort_by_key(|r| r.start);
    out
}

fn in_label(labels: &[Range<usize>], i: usize) -> bool {
    let after = labels.partition_point(|l| l.start <= i);
    after > 0 && labels[after - 1].contains(&i)
}

/// The end of the string or template at `i`. Gives up on templates inside
/// templates, and on very long ones.
fn string_end(b: &[u8], i: usize) -> Option<usize> {
    let quote = *b.get(i)?;
    if !matches!(quote, b'"' | b'\'' | b'`') {
        return None;
    }
    let mut at = i + 1;
    while at < i + (1 << 12) {
        match *b.get(at)? {
            c if c == quote => return Some(at),
            b'\\' => at += 1,
            b'$' if quote == b'`' && b.get(at + 1) == Some(&b'{') => at = closing(b, at + 1)?,
            _ => {}
        }
        at += 1;
    }
    None
}

/// Does a script take the name of an element's tag, other than to compare it?
fn reads_tags(src: &str) -> bool {
    ["localName", "tagName", "nodeName"].iter().any(|name| {
        words(src, name).any(|i| {
            let mut rest = &src[i + name.len()..];
            for case in [".toLowerCase()", ".toUpperCase()"] {
                rest = rest.strip_prefix(case).unwrap_or(rest);
            }
            let rest = rest.trim_start();
            !rest.starts_with("==") && !rest.starts_with("!=")
        })
    })
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Places where `name` stands as a whole word.
pub fn words<'a>(src: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    src.match_indices(name).map(|m| m.0).filter(move |i| {
        !src[..*i].ends_with(name_char) && !src[i + name.len()..].starts_with(name_char)
    })
}

/// Functions such as `el("button", …)` that only make an element of their first
/// argument, by the file they can be called in.
///
/// This has to be certain, so it asks for little it could misread: the name
/// has one meaning in the file, and the parameter goes to `createElement` and
/// is written nowhere else, not even in a comment.
fn makers(files: &[Source]) -> HashMap<String, BTreeSet<String>> {
    let mut out: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut exported: HashSet<(String, &str)> = HashSet::new();
    let scripts = || {
        files
            .iter()
            .filter(|f| script(f) || f.path.ends_with(".html"))
    };
    for f in scripts() {
        let src = f.text.as_str();
        let parameters: BTreeSet<&str> = src
            .match_indices(".createElement(")
            .map(|(i, call)| {
                let rest = &src[i + call.len()..];
                &rest[..rest.find(|c| !name_char(c)).unwrap_or(0)]
            })
            .filter(|p| !p.is_empty())
            .collect();
        // There are a few at most, except in files made to waste time.
        for parameter in parameters.into_iter().take(32) {
            let Some((name, at)) = taking(src, parameter) else {
                continue;
            };
            if only_called(src, name, |i| i == at) {
                out.entry(f.path.clone())
                    .or_default()
                    .insert(name.to_string());
                let line = src[..at].rfind('\n').map_or(0, |n| n + 1);
                if src[line..at].trim_start().starts_with("export ") {
                    exported.insert((f.path.replace('\\', "/"), name));
                }
            }
        }
    }
    for f in scripts() {
        for (names, span, from) in imports(&f.text) {
            for name in names {
                let mut origins = origins(&f.path, from).into_iter();
                let ours = origins.any(|o| exported.contains(&(o, name)));
                if ours && only_called(&f.text, name, |i| span.contains(&i)) {
                    out.entry(f.path.clone())
                        .or_default()
                        .insert(name.to_string());
                }
            }
        }
    }
    out
}

/// Every place but `at` calls the function. A parameter or variable of the same
/// name would stand somewhere without a parenthesis.
fn only_called(src: &str, name: &str, at: impl Fn(usize) -> bool) -> bool {
    words(src, name).all(|i| {
        at(i)
            || (src[i + name.len()..].starts_with('(')
                && !src[..i]
                    .trim_end_matches([' ', '\n', '*'])
                    .ends_with("function"))
    })
}

/// The one function that has this as its first parameter, and only gives it to
/// `createElement`: its name and where that stands.
fn taking<'a>(src: &'a str, parameter: &'a str) -> Option<(&'a str, usize)> {
    let mut found = None;
    for i in words(src, parameter) {
        let before = src[..i].trim_end();
        let end = i + parameter.len();
        if before.ends_with(".createElement(") && src[end..].trim_start().starts_with([')', ',']) {
            continue;
        }
        let mut head = before.strip_suffix('(')?.trim_end();
        if head.ends_with('>') {
            // Type parameters; no attempt at `=>` or comparisons.
            head = head[..head.rfind('<')?].trim_end();
        }
        let last = |s: &'a str| &s[s.trim_end_matches(name_char).len()..];
        let name = match head.strip_suffix('=') {
            // const el = (tag, …) => …
            Some(h) => last(h.trim_end()),
            None => last(head),
        };
        let at = name.as_ptr() as usize - src.as_ptr() as usize;
        let keyword = src[..at].trim_end();
        let ok = if head.ends_with('=') {
            let open = before.len() - 1;
            let after = skip_space(src.as_bytes(), closing(src.as_bytes(), open)? + 1);
            // `:` starts the type of the result.
            last(keyword) == "const" && src[after..].starts_with([':', '='])
        } else {
            last(keyword) == "function"
        };
        if !ok || name.is_empty() || found.is_some() {
            return None;
        }
        found = Some((name, at));
    }
    found
}

/// `import { a, b } from "./c"`: the names, where they are, and from what.
/// Renamed ones are left out.
fn imports(src: &str) -> Vec<(Vec<&str>, Range<usize>, &str)> {
    let mut out = Vec::new();
    for i in words(src, "import") {
        let Some(rest) = src[i + 6..].trim_start().strip_prefix('{') else {
            continue;
        };
        let Some(end) = rest.bytes().take(1 << 12).position(|c| c == b'}') else {
            continue;
        };
        let (names, after) = (&rest[..end], &rest[end + 1..]);
        let Some(after) = after.trim_start().strip_prefix("from") else {
            continue;
        };
        let at = src.len() - after.trim_start().len();
        if let Some(from) = literal(src, at) {
            let names = names.split(',').map(str::trim);
            let plain = |n: &&str| !n.is_empty() && n.chars().all(name_char);
            out.push((names.filter(plain).collect(), i..from.end, from.of(src)));
        }
    }
    out
}

/// The files that `import … from "./b"` can mean.
pub fn origins(file: &str, from: &str) -> Vec<String> {
    let origin = resolve(file, from);
    let ends = [
        "",
        ".js",
        ".ts",
        ".mjs",
        ".jsx",
        ".tsx",
        ".vue",
        ".svelte",
        ".astro",
        "/index.js",
        "/index.ts",
        "/index.mjs",
        "/index.jsx",
        "/index.tsx",
    ];
    let mut out: Vec<String> = ends.iter().map(|e| format!("{origin}{e}")).collect();
    // TypeScript is imported by the name of what it will be.
    for (js, ts) in [(".js", ".ts"), (".js", ".tsx"), (".jsx", ".tsx")] {
        out.extend(origin.strip_suffix(js).map(|o| format!("{o}{ts}")));
    }
    out
}

/// `./b` seen from `src/a.js` is `src/b`.
fn resolve(file: &str, from: &str) -> String {
    let file = file.replace('\\', "/");
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    if !from.starts_with('.') {
        return String::new(); // a package
    }
    for p in from.split('/') {
        match p {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The tags and scripts of an HTML file. Text on the page is not a class.
fn tags(src: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut i = 0;
    let after = |from: usize, what: &str| {
        src[from..]
            .find(what)
            .map_or(src.len(), |p| from + p + what.len())
    };
    while let Some(p) = src[i..].find('<') {
        let start = i + p;
        let rest = &src[start..];
        if rest.starts_with("<!--") {
            i = after(start, "-->");
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            i = match tag(src, start + 1) {
                (Some(_), end) => end,
                (None, _) => src.len(), // broken; look at all of it
            };
            if rest.len() >= 7 && rest.as_bytes()[..7].eq_ignore_ascii_case(b"<script") {
                i = after(i, "</script");
            }
            out.push((start, &src[start..i]));
        } else {
            i = start + 1;
        }
    }
    out
}

/// Expressions that replace all classes of an element, as in
/// `e.className = on ? "a b" : "a"`: everything the element gets is in them.
fn replacing(src: &str, values: &Values, index: usize) -> Vec<(usize, Span, Read)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    for (i, w) in src.match_indices(".className") {
        let at = skip_space(b, i + w.len());
        if b.get(at) != Some(&b'=') || matches!(b.get(at + 1), Some(b'=' | b'>')) {
            continue;
        }
        if let Some((read, end)) = values.read_from(index, at + 1) {
            out.push((index, Span::new(at + 1, end), read));
        }
    }
    out
}

/// The words of a string, and where they start.
fn starts(src: &str, span: Span) -> impl Iterator<Item = (&str, usize)> {
    let text = span.of(src);
    text.split_ascii_whitespace()
        .map(move |w| (w, w.as_ptr() as usize - src.as_ptr() as usize))
}

/// How a script handles the classes of elements, where it is not literal.
#[derive(Default)]
struct Runtime {
    /// Adds something unknown to the classes an element has.
    adds: Option<usize>,
    /// Replaces all of them with the value of a variable.
    replaces: Option<usize>,
    reads: bool,
    /// As in [`Findings`].
    nothing: bool,
}

fn runtime_classes(src: &str, values: &Values, index: usize) -> Runtime {
    let b = src.as_bytes();
    let nothing = Cell::new(false);
    let fine = |read: Option<&Read>| {
        nothing.set(nothing.get() | read.is_some_and(|r| r.nothing));
        read.is_some()
    };
    // Of the call whose parenthesis is there.
    let arguments = |open: usize| values.arguments(index, open).map(|a| a.0);
    let all_known =
        |open: usize| arguments(open).is_some_and(|a| a.iter().all(|a| fine(a.as_ref())));
    let first_known =
        |open: usize| arguments(open).is_some_and(|a| fine(a.first().and_then(Option::as_ref)));
    let calls = |what: &'static str| src.match_indices(what).map(move |(i, w)| (i, i + w.len()));
    let mut out = Runtime::default();
    let first = |place: &mut Option<usize>, i: usize| {
        *place = Some(place.map_or(i, |p| p.min(i)));
    };

    for (i, end) in calls(".classList") {
        let rest = &src[end..];
        let harmless = [".remove(", ".contains(", ".length", ".forEach("];
        let fine = harmless.iter().any(|h| rest.starts_with(h))
            || if rest.starts_with(".toggle(") {
                first_known(end + 7)
            } else {
                let all = [".add(", ".replace("];
                let call = all.iter().find(|c| rest.starts_with(**c));
                call.is_some_and(|c| all_known(end + c.len() - 1))
            };
        if !fine {
            first(&mut out.adds, i);
        }
    }
    for (i, end) in calls(".className") {
        if b.get(end).is_some_and(|c| c.is_ascii_alphanumeric()) {
            continue; // a longer name
        }
        let at = skip_space(b, end);
        match &b[at..] {
            [b'=', b'=' | b'>', ..] | [b'!', b'=', ..] => {}
            [b'+', b'=', ..] => {
                let read = values.read_from(index, at + 2);
                if !fine(read.as_ref().map(|r| &r.0)) {
                    first(&mut out.adds, i);
                }
            }
            [b'=', ..] if fine(values.read_from(index, at + 1).as_ref().map(|r| &r.0)) => {}
            [b'=', ..] => match value(src, at + 1) {
                Value::Literal => {}
                Value::Plain => first(&mut out.replaces, i),
                Value::Other => first(&mut out.adds, i),
            },
            _ => out.reads = true,
        }
    }
    for (i, end) in calls("setAttribute(") {
        let name = literal(src, skip_space(b, end));
        if name.is_some_and(|n| !n.of(src).eq_ignore_ascii_case("class")) {
            continue;
        }
        let comma = match name {
            Some(n) => Some(skip_space(b, n.end + 1)),
            None => src[end..].find([',', '(', ')']).map(|p| end + p),
        };
        match comma.filter(|c| b.get(*c) == Some(&b',')) {
            Some(c) if fine(values.read_from(index, c + 1).as_ref().map(|r| &r.0)) => {}
            Some(c) => match value(src, c + 1) {
                Value::Literal => {}
                Value::Plain => first(&mut out.replaces, i),
                Value::Other => first(&mut out.adds, i),
            },
            None => first(&mut out.adds, i),
        }
    }
    for (_, end) in calls("getAttribute(") {
        let name = literal(src, skip_space(b, end));
        out.reads |= name.is_none_or(|n| n.of(src).eq_ignore_ascii_case("class"));
    }
    out.reads |= src.contains(".attributes");
    // `const { className } = element`
    for (i, w) in src.match_indices("className") {
        out.reads |=
            src[..i].trim_end().ends_with('{') || b.get(skip_space(b, i + w.len())) == Some(&b'}');
    }
    for (i, end) in [".addClass(", ".toggleClass("].into_iter().flat_map(calls) {
        if !first_known(end - 1) {
            first(&mut out.adds, i);
        }
    }
    out.nothing = nothing.get();
    out
}

enum Value {
    Literal,
    /// Some string from elsewhere, as it is: variables, choices between them,
    /// and `classes()`.
    Plain,
    Other,
}

/// The expression that starts here, up to the end of the statement or argument.
/// Whatever could make a new string out of others is `Other`.
fn value(src: &str, start: usize) -> Value {
    let b = src.as_bytes();
    let start = skip_space(b, start);
    let mut literals = 0;
    let mut others = 0;
    let mut depth = 0;
    let mut i = start;
    while let Some(&c) = b.get(i) {
        let before = src[start..i].trim_end();
        let open = before.is_empty() || before.ends_with(['?', ':', '|', '&', '=', '(']);
        match c {
            b';' => break,
            b')' | b',' | b'}' if depth == 0 => break,
            b')' => depth -= 1,
            b'(' if open => depth += 1,
            // Read as a call of the helper; what it cannot read is kept.
            b'(' if before.ends_with("classes") => match closing(b, i) {
                Some(end) => i = end,
                None => return Value::Other,
            },
            b'\n' if depth == 0 && !open => {
                let goes_on = |c: &u8| !(c.is_ascii_alphanumeric() || b"_$})/;".contains(c));
                if !b.get(skip_space(b, i)).is_some_and(goes_on) {
                    break;
                }
            }
            b'"' | b'\'' | b'`' => match literal(src, i) {
                Some(s) => {
                    literals += 1;
                    i = s.end;
                }
                None => return Value::Other,
            },
            c if c.is_ascii_whitespace() => {}
            c if c.is_ascii_alphanumeric() || b"_$.?:|&=!".contains(&c) => others += 1,
            _ => return Value::Other,
        }
        i += 1;
    }
    match (literals, others) {
        (0, 0) => Value::Other,
        (_, 0) => Value::Literal,
        _ => Value::Plain,
    }
}

/// The parenthesis that closes this one. Gives up on templates, comments and
/// regular expressions.
fn closing(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut i = open;
    loop {
        match b.get(i)? {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'`' | b'/' => return None,
            q @ (b'"' | b'\'') => {
                i += 1;
                while b.get(i)? != q {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            _ => {}
        }
        if depth == 0 {
            return Some(i);
        }
        i += 1;
    }
}

struct Call {
    name: Span,
    /// Something that is not a literal is added to the result.
    joined: bool,
    /// Axes whose value cannot be read.
    unknown: Vec<String>,
    /// As in [`Findings`].
    nothing: bool,
}

/// `classes("button", { tone: "danger", size })`, as far as it can be read.
fn helper_calls(src: &str, values: &Values, index: usize) -> Vec<(usize, Call)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    for (i, w) in src.match_indices("classes(") {
        let glued = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'$' || *c == b'.';
        if i > 0 && glued(&b[i - 1]) {
            continue;
        }
        let Some((name, axes, end)) = values.helper(index, i + w.len() - 1) else {
            continue;
        };
        let nothing = axes.iter().flat_map(|a| &a.1).any(|r| r.nothing);
        let unknown = axes.into_iter().filter(|a| a.1.is_none()).map(|a| a.0);
        let call = Call {
            name,
            joined: joined(src, i, end) || !values.alone(index, i),
            unknown: unknown.collect(),
            nothing,
        };
        out.push((i, call));
    }
    out
}

/// Is more than a literal added to the string that `src[start..end]` gives?
fn joined(src: &str, start: usize, end: usize) -> bool {
    let b = src.as_bytes();
    let before = src[..start].trim_end();
    if let Some(before) = before.strip_suffix("${") {
        // The rest of the template, if it is as simple as it looks.
        let open = before.rfind('`').map(|p| p + 1);
        let after = skip_space(b, end);
        let close = src[after..].find('`').map(|p| after + p);
        let (Some(open), Some(close)) = (open, close) else {
            return true;
        };
        return b[after] != b'}'
            || src[open..before.len()].contains("${")
            || src[after..close].contains("${");
    }
    let next = skip_space(b, end);
    before.ends_with('+')
        || match b.get(next) {
            Some(b'.') => true,
            Some(b'+') => literal(src, skip_space(b, next + 1))
                .is_none_or(|s| b.get(skip_space(b, s.end + 1)) == Some(&b'+')),
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, compile};

    const RECIPES: &str = "@recipe btn { \
        @axis tone(plain, danger, ghost) default(plain); @axis size(sm, lg, h2); \
        @variant tone(danger, ghost) {} @variant size(sm, lg, h2) {} } \
        @recipe card { @axis density(cozy, tight) default(cozy); @variant density(tight) {} } \
        @recipe both { @compose btn, card; }";

    /// What is left out, and for what there was a reason not to.
    fn pruned(files: &[(&str, &str)], keep: &[&str]) -> (String, usize) {
        let source = |path: &str, text: &str| Source {
            path: path.into(),
            text: text.into(),
        };
        let files = files.iter().map(|f| source(f.0, f.1)).collect();
        let options = Options {
            prune: Some(Prune {
                files,
                keep: keep.iter().map(|k| k.to_string()).collect(),
            }),
            ..Options::default()
        };
        let c = compile(&[source("r.ubis.css", RECIPES)], &options);
        let p = c.pruned.unwrap();
        let recipes = p.recipes.iter().map(|r| c.model.recipes[*r].name.clone());
        let values: BTreeSet<_> = p.values.iter().map(|v| v.2.clone()).collect();
        let list: Vec<_> = recipes.chain(values).collect();
        (list.join(" "), p.kept.len())
    }

    #[test]
    fn only_what_static_markup_cannot_use() {
        let p = |text: &str| pruned(&[("a.html", text)], &[]);
        for (text, want) in [
            ("", "btn card both"),
            ("<b class='btn'>", "card both danger ghost lg sm"),
            ("<b class='btn danger h2'>", "card both ghost lg sm"),
            // The name occurs, whatever for.
            ("<b class='btn'>ghost-like h1", "card both danger lg sm"),
            (
                "<b class='btn'><i class='card'>",
                "both danger ghost lg sm tight",
            ),
            (
                "<b class='btn'>btn or btn</b>",
                "card both danger ghost lg sm",
            ),
            ("<b class='both btn card'>", "danger ghost lg sm tight"),
        ] {
            // "h2" has no letters but "h", so it needs one to be left out.
            let (got, kept) = p(text);
            let got = got.replace(" h2", "");
            assert_eq!((got.as_str(), kept), (want, 0), "{text}");
        }
    }

    #[test]
    fn whatever_cannot_be_read_is_kept() {
        for (path, text) in [
            ("a.vue", "<b class='btn' :class='x'>"),
            ("a.tsx", "<b className={`btn ${x}`}>"),
            ("a.tsx", "<b className={'btn ' + x}>"),
            ("a.tsx", "<b {...p} className='btn'>"),
            ("a.tsx", "<Btn className='btn'>"),
            ("a.svelte", "<b class={['btn', x]}>"),
            ("a.js", "div({ class: 'btn' })"),
            ("a.js", "cx('btn', x)"),
            ("a.js", "classes('btn', x)"),
            ("a.js", "classes('btn', { ...x })"),
            ("a.html", "<b class='btn'><script>f('btn', x)</script>"),
            ("a.php", "<b class=\"btn <?= $x ?>\">"),
            ("a.pug", "b.btn(class=x)"),
            ("a.json", "{\"class\": \"btn\"}"),
        ] {
            let (got, kept) = pruned(&[(path, text)], &[]);
            assert_eq!((got.as_str(), kept), ("card both", 1), "{path} {text}");
        }
        for text in [
            "e.classList.add(x)",
            "e.classList.add('a', x)",
            "e.classList.toggle(x, true)",
            "const l = e.classList;",
            "e.className += 'a' + x",
            "e.className += x",
            "e.className = 'a ' + x",
            "e.className = a\n  + x",
            "e.className = `${a} ${x}`",
            "e.className = [a, x].join(' ')",
            "e.className = f(a, x)",
            "e.setAttribute('class', a + x)",
            "e.setAttribute(n(), x)",
            "$(e).addClass(x)",
            // Replacing is not enough when old classes are in the new string.
            "const y = e.className + x; e.className = y",
            "const y = e.getAttribute('class') + x; e.setAttribute('class', y)",
            "const { className } = e; const y = className + x; e.className = y",
        ] {
            let files = [("a.html", "<b class='btn'>"), ("b.js", text)];
            assert_eq!(pruned(&files, &[]), (String::new(), 1), "{text}");
        }
        for text in [
            "e.classList.add('a', 'c')",
            "e.classList.toggle('a', x)",
            "e.classList.remove(x)",
            "if (e.className == x) e.className = 'a'",
            "e.setAttribute('id', x)",
            "e.setAttribute('id', `a${x}`)",
            // A string that replaces all classes must name the recipe itself.
            "e.className = x",
            "e.className = a ? 'c' : x.y ?? z\nf(a + b)",
            "e.className = (a || x)",
            "e.setAttribute('class', x)",
            "e.setAttribute(n, x)",
            "e.setAttribute(n, 'a')",
            "if (e.className !== x) e.className = x",
        ] {
            let files = [("a.html", "<b class='btn'>"), ("b.js", text)];
            assert_eq!(pruned(&files, &[]).1, 0, "{text}");
        }
    }

    #[test]
    fn strings_that_replace_all_classes() {
        let p = |js: &str| {
            let (got, kept) = pruned(&[("a.html", "<b class='btn'>"), ("b.js", js)], &[]);
            (got.replace(" h2", ""), kept)
        };
        let all = "card both danger ghost lg sm";
        for (js, want) in [
            ("e.className = classes('btn')", (all, 0)),
            (
                "e.className = classes('btn', { tone: x })",
                ("card both lg sm", 1),
            ),
            (
                "const c = classes('btn', { size: 'lg' }); e.className = c",
                ("card both danger ghost sm", 0),
            ),
            ("const btn = classes('btn'); e.className = btn;", (all, 0)),
            // The place that names the recipe cannot be read.
            ("const c = f('btn', x); e.className = c", ("card both", 1)),
            (
                "const c = classes('btn') + ' ' + x; e.className = c",
                ("card both", 1),
            ),
            (
                "const c = `${classes('btn')} ${x}`; e.className = c",
                ("card both", 1),
            ),
            (
                "const c = classes('btn').concat(x); e.className = c",
                ("card both", 1),
            ),
            (
                "const c = x + classes('btn'); e.className = c",
                ("card both", 1),
            ),
            ("const c = classes('btn') + ' a'; e.className = c", (all, 0)),
            ("const c = `${classes('btn')} a`; e.className = c", (all, 0)),
            // The value occurs, if in capitals.
            (
                "const c = classes('btn', { tone: s.toLowerCase() }); f('GHOST')",
                ("card both lg sm", 1),
            ),
        ] {
            let got = p(js);
            assert_eq!((got.0.as_str(), got.1), want, "{js}");
        }
        assert_eq!(p("s = 'Danger'.toLowerCase()").0, "card both ghost lg sm");
    }

    #[test]
    fn choices_between_strings_can_be_read() {
        let p = |path: &str, text: &str| {
            let (got, kept) = pruned(&[(path, text)], &[]);
            (got.replace(" h2", ""), kept)
        };
        let known = ("card both ghost lg sm".to_string(), 0);
        for (path, text) in [
            ("a.js", "classes('btn', { tone: on ? 'danger' : 'plain' })"),
            (
                "a.js",
                "classes('btn', { tone: a?.b === 'x' ? 'danger' : undefined })",
            ),
            (
                "a.js",
                "classes('btn', { tone: (a ? b : c) ? ('danger') : d ? null : 'plain' })",
            ),
            (
                "a.js",
                "classes('btn', { tone: a ? b ? 'danger' : 'plain' : 'plain', })",
            ),
            ("a.tsx", "<b className={on ? 'btn danger' : 'btn'}>"),
            (
                "a.tsx",
                "<b className={(on && 'btn danger') || \"btn\"} x={y}>",
            ),
            ("a.tsx", "<b className={on && 'btn danger'}>"),
            ("a.vue", "<b :class=\"on ? 'btn danger' : 'btn'\">"),
            ("a.vue", "<b class='btn' :class=\"on ? 'danger' : ''\">"),
            ("a.js", "classes('btn', { tone: on && 'danger' })"),
            ("a.js", "classes('btn', { tone: { a: 'danger' }[x] })"),
            ("a.tsx", "<b className={`btn ${on ? 'danger' : ''}`}>"),
            (
                "a.tsx",
                "<b className={'btn ' + (on ? 'danger' : 'plain')}>",
            ),
            (
                "a.tsx",
                "<b className={['btn', on && 'danger'].filter(Boolean).join(' ')}>",
            ),
            ("a.svelte", "<b class={['btn', { danger: on }]}>"),
            ("a.vue", "<b class='btn' :class=\"{ danger: on }\">"),
            (
                "a.vue",
                "<b class='btn' :class=\"[on ? 'danger' : '', { plain }]\">",
            ),
            ("a.js", "e.className = 'btn danger'"),
            ("a.js", "e.className = on ? 'btn danger' : 'btn';"),
            ("a.js", "e.className = on\n  ? 'btn danger'\n  : 'btn'\nf()"),
        ] {
            assert_eq!(p(path, text), known, "{text}");
        }
        for (path, text) in [
            ("a.js", "classes('btn', { tone: on ? 'danger' : x })"),
            ("a.js", "classes('btn', { tone: x || 'danger' })"),
            ("a.js", "classes('btn', { tone: x ?? 'danger' })"),
            ("a.js", "classes('btn', { tone: on ? 'danger' : 'gh' + x })"),
            (
                "a.js",
                "classes('btn', { tone: f(on ? 'danger' : 'plain') })",
            ),
            ("a.js", "classes('btn', { tone: (y = 'danger', x) })"),
        ] {
            let (got, kept) = p(path, text);
            assert_eq!((got.as_str(), kept), ("card both lg sm", 1), "{text}");
        }
        for (path, text) in [
            ("a.tsx", "<b className={on ? 'btn danger' : x}>"),
            ("a.tsx", "<b className={on ? 'btn danger' : 'btn ' + x}>"),
            ("a.tsx", "<b className={(on ? 'btn danger' : 'btn') + x}>"),
            ("a.tsx", "<b className={on ? 'btn danger' : 'btn'} {...p}>"),
            ("a.tsx", "<Btn className={on ? 'btn danger' : 'btn'}>"),
            ("a.vue", "<b class='btn' :class=\"on ? 'danger' : x\">"),
            ("a.vue", "<b class='btn danger' :class=\"[x]\">"),
            ("a.vue", "<b class='btn danger' :class=\"{ [x]: on }\">"),
            ("a.vue", "<b class='btn danger' :class=\"{ ...x }\">"),
            // Two pieces could make a new word.
            ("a.tsx", "<b className={`btn dan${on ? 'ger' : 'x'}`}>"),
            (
                "a.tsx",
                "<b className={'btn' + (on ? ' danger' : '') + 'x'}>",
            ),
            ("a.tsx", "<b className={['btn', 'danger'].join(sep)}>"),
            ("a.tsx", "<b className={['btn', 'danger'].join('-')}>"),
            ("a.tsx", "<b className={`btn danger ${x}`}>"),
            ("a.js", "x = on ? 'btn danger' : 'btn'"),
            ("a.js", "e.className = on ? 'btn danger' : 'btn'\n + x"),
            ("a.js", "e.className = 'btn danger ' + x"),
        ] {
            let (got, kept) = p(path, text);
            assert!(kept == 1 && !got.contains("ghost"), "{text}: {got}");
        }
    }

    #[test]
    fn labels_are_not_classes() {
        let kept =
            |path: &str, text: &str| pruned(&[("a.html", "<b class='btn'>"), (path, text)], &[]).1;
        for (path, text) in [
            (
                "b.js",
                "e.setAttribute('aria-label', `my btn ${i + f({ a })} btn`)",
            ),
            ("b.js", "e.setAttribute('aria-label', 'btn ' + x)"),
            ("b.js", "el('i', { \"aria-label\": `${name} btn` })"),
            ("b.jsx", "<i aria-label='a btn' />"),
            ("b.jsx", "<i aria-label={`btn ${x}`} />"),
        ] {
            assert_eq!(kept(path, text), 0, "{text}");
        }
        for (path, text) in [
            ("b.js", "e.setAttribute('aria-label', a); f(`btn ${x}`)"),
            ("b.js", "e.setAttribute('aria-label', `a`, `btn ${x}`)"),
            ("b.js", "e.setAttribute('aria-label', `${`btn ${x}`}`)"),
            ("b.js", "e.setAttribute('data-x', `btn ${x}`)"),
            ("b.js", "const aria-label = 1, c = `btn ${x}`"),
            ("b.js", "e.setAttribute('aria-label', `btn ${x}"),
        ] {
            assert_eq!(kept(path, text), 1, "{text}");
        }
    }

    #[test]
    fn names_of_tags_are_not_classes() {
        let html = ("a.html", "<b class='btn'>");
        let kept = |js: &str| pruned(&[html, ("b.js", js)], &[]).1;
        let el = "const el = (tag, c, ...k) => { const e = document.createElement(tag); \
                  e.className = c; e.append(...k); return e; };";
        for js in [
            "document.createElement('btn')",
            "e.target.closest('btn')",
            "if (e.tagName.toLowerCase() === 'x') document.createElement('btn')",
            &format!("{el} el('btn', x, `a${{b}}`); el('i', '', el('btn'))"),
            "function el(tag) { return document.createElement(tag) } el('btn', x)",
            "function el<K extends T>(tag: K, x = {}): T[K] { d.createElement(tag) } el('btn')",
            "export const el = (tag: string): Y => d.createElement(tag, {}); el('btn')",
        ] {
            assert_eq!(kept(js), 0, "{js}");
        }
        for js in [
            // Not known to be such a function.
            "el('btn', x)",
            "createElement('btn', x)",
            "x.el('btn'); function el(tag) { return document.createElement(tag) }",
            // The parameter goes somewhere else too.
            "const el = (tag, c) => { const e = document.createElement(tag); f(tag + c) }; el('btn')",
            "function el(tag, c) { d.createElement(tag); return tag + c } el('btn', x)",
            "function el(tag, c) { d.createElement(tag); return `${tag} ${c}` } el('btn', x)",
            "function el(c, tag) { d.createElement(tag) } el('btn', x)",
            // The name means something else somewhere.
            &format!("{el} (el) => el('btn', x)"),
            &format!("{el} {{ function el(a, b) {{}} el('btn', x) }}"),
            &format!("{el} {{ const el = f; el('btn', x) }}"),
            "let el = (tag) => d.createElement(tag); el = f; el('btn', x)",
            // Not the whole string, or not the first argument.
            &format!("{el} el('btn a', x)"),
            &format!("{el} el('i', 'btn', x)"),
            &format!("{el} el('btn' + x)").replace("'btn' + x", "`btn ${x}`"),
            // The name comes back as a string.
            &format!("{el} const y = el('btn').localName + x; e.className = y"),
        ] {
            assert!(kept(js) > 0, "{js}");
        }

        let across = |a: &str, b: &str| {
            let files = [html, ("src/lib/dom.js", a), ("src/app/b.js", b)];
            pruned(&files, &[]).1
        };
        let dom = "export function el(tag) { return document.createElement(tag) }";
        assert_eq!(
            across(dom, "import { x, el } from '../lib/dom.js'; el('btn')"),
            0
        );
        assert_eq!(across(dom, "import { el } from '../lib/dom'; el('btn')"), 0);
        assert_eq!(
            across(dom, "import { el } from './dom.js'; el('btn', x)"),
            1
        );
        assert_eq!(across(dom, "import { el } from 'dom'; el('btn', x)"), 1);
        assert_eq!(
            across(dom, "import { y as el } from '../lib/dom'; el('btn', x)"),
            1
        );
        assert_eq!(
            across(dom, "import { el } from '../lib/dom'; (el) => el('btn', x)"),
            1
        );
        assert_eq!(
            across(&dom[7..], "import { el } from '../lib/dom'; el('btn', x)"),
            1
        );
    }

    #[test]
    fn helper_calls_are_read_axis_by_axis() {
        let p = |text: &str| pruned(&[("a.tsx", text)], &[]).0.replace(" h2", "");
        assert_eq!(p("classes('btn')"), "card both danger ghost lg sm");
        assert_eq!(
            p("classes('btn', { tone: 'danger' })"),
            "card both ghost lg sm"
        );
        assert_eq!(p("classes('btn', { tone })"), "card both lg sm");
        assert_eq!(
            p("classes('btn', { size: f(1, '}') ? a : b, tone: \"danger\", })"),
            "card both ghost"
        );
        // The composed recipes read the same modifiers.
        assert_eq!(p("classes('both', { tone, density })"), "h2 lg sm");
        assert_eq!(
            p("type T = Recipes['btn']['tone']"),
            "card both danger ghost lg sm"
        );
    }

    #[test]
    fn asking_to_keep() {
        let html = [("a.html", "<b class='btn'>")];
        let p = |keep: &[&str]| pruned(&html, keep).0.replace(" h2", "");
        assert_eq!(p(&["btn ghost size:lg"]), "card both danger sm");
        assert_eq!(p(&["btn *", "card"]), "both tight");
        assert_eq!(p(&["both"]), "danger ghost lg sm tight");
    }

    /// Files of which the first uses `btn` with something in `tone`.
    fn tone(files: &[(&str, &str)]) -> (String, usize) {
        let (got, kept) = pruned(files, &[]);
        (got.replace(" h2", ""), kept)
    }

    #[test]
    fn values_are_followed() {
        let known = ("card both ghost lg sm".to_string(), 0);
        for js in [
            // Variables.
            "const t = on ? 'danger' : 'plain'; classes('btn', { tone: t })",
            "const tone: Tone = on ? 'danger' : 'plain'\nclasses('btn', { tone })",
            "const a = 'danger', b = f(); const t = a2; const a2 = 'danger'; classes('btn', { tone: t })",
            "let t = 'plain'; if (x) t = 'danger'; classes('btn', { tone: t })",
            "let t; if (x) { t = 'danger' } classes('btn', { tone: t })",
            "function A() { const t = 'plain'; f(t) } function B() { const t = 'danger'; classes('btn', { tone: t }) }",
            "const t = 'danger'; o.t = x; f({ t: x }); g(t); <I t={x} />; classes('btn', { tone: t })",
            "const t = 'danger'; // t = x\nconst s = 'my t'; classes('btn', { tone: t })",
            "const t = /[/'\"]t/.test(x) ? 'danger' : 'plain'; classes('btn', { tone: t })",
            // Tables.
            "const T = { a: 'danger', 'b-c': 'plain' }; classes('btn', { tone: T[x] })",
            "const T = { a: 'danger' } as const; classes('btn', { tone: T[x as keyof typeof T] })",
            "const T: Record<A, B> = { [a]: 'danger', 2: 'plain' }; classes('btn', { tone: T[x] ?? 'plain' })",
            "const T = Object.freeze({ a: 'danger' }); classes('btn', { tone: T.a })",
            "const T = { a: 'danger' }; Object.keys(T).map(f); classes('btn', { tone: T?.[x] })",
            "const A = { a: 'danger' }; const T = { ...A, b: 'plain' }; if (T.a === x) classes('btn', { tone: T[x] })",
            "const T = ['plain', 'danger']; T.includes(x); classes('btn', { tone: T[+on] })",
            "const d = 'danger'; const T = { d }; classes('btn', { tone: T[x] })",
            // Functions.
            "const f = (x) => x > 1 ? 'danger' : 'plain'; classes('btn', { tone: f(n) })",
            "const f = x => { if (x) return 'danger'; return 'plain' }; classes('btn', { tone: f(n) })",
            "function f(x: number): Tone { switch (x) { case 1: return 'danger'\n default: return } } classes('btn', { tone: f(n) })",
            "const f = function (x) { return T[x] }; const T = { a: 'danger' }; classes('btn', { tone: f(n) })",
            // Parameters.
            "function b(t) { return classes('btn', { tone: t }) } b('danger'); b(on ? 'plain' : 'danger')",
            "const b = (l, t = 'plain') => classes('btn', { tone: t }); b(x, 'danger'); b(x)",
            "const b = (t: Tone) => classes('btn', { tone: t }); b('danger')",
        ] {
            assert_eq!(tone(&[("a.tsx", js)]), known, "{js}");
        }
    }

    #[test]
    fn names_that_could_mean_something_else_are_not_followed() {
        for js in [
            "classes('btn', { tone: t })",
            "const t = x; classes('btn', { tone: t })",
            // Another variable of that name.
            "const t = 'danger'; const f = (t) => classes('btn', { tone: t }); f(x)",
            "const t = 'danger'; const f = t => classes('btn', { tone: t }); f(x)",
            "const t = 'danger'; function f({ t }) { classes('btn', { tone: t }) } f(x)",
            "const t = 'danger'; function f({ a: t }) { classes('btn', { tone: t }) } f(x)",
            "const t = 'danger'; function f({ t = 'plain' } = {}) { classes('btn', { tone: t }) } f(x)",
            "const t = 'danger'; function f([, t]) { classes('btn', { tone: t }) } f(x)",
            "const t = 'danger'; function f(...t) { classes('btn', { tone: t }) }",
            "const t = 'danger'; class A { f(t) { classes('btn', { tone: t }) } }",
            "const t = 'danger'; { const { t } = x; classes('btn', { tone: t }) }",
            "const t = 'danger'; { const [t] = x; classes('btn', { tone: t }) }",
            "const t = 'danger'; { let a, t; t = x; classes('btn', { tone: t }) }",
            "const t = 'danger'; { const a = 1, t = x; classes('btn', { tone: t }) }",
            "const t = 'danger'; for (const t of x) classes('btn', { tone: t })",
            "const t = 'danger'; for (const { t } of x) classes('btn', { tone: t })",
            "const t = 'danger'; try {} catch (t) { classes('btn', { tone: t }) }",
            "const t = 'danger'; { function t() {} classes('btn', { tone: t }) }",
            "const t = 'danger'; { class t {} classes('btn', { tone: t }) }",
            "import t from './x'; { const t = 'danger' } classes('btn', { tone: t })",
            "const t = 'danger'; f(<i>it's</i>, (t) => classes('btn', { tone: t }), 'x')",
            // Assigned in ways that are not followed.
            "let t = 'danger'; t = x; classes('btn', { tone: t })",
            "let t = 'danger'; t += x; classes('btn', { tone: t })",
            "let t = 'danger'; t ??= x; classes('btn', { tone: t })",
            "let t = 'danger'; [t] = x; classes('btn', { tone: t })",
            "let t = 'danger'; ({ t } = x); classes('btn', { tone: t })",
            "let t = 'danger'; ({ a: t } = x); classes('btn', { tone: t })",
            "let t = 'danger'; for (t of x) classes('btn', { tone: t })",
            "let t = 'danger'\nt = t + x\nclasses('btn', { tone: t })",
            // Tables that change, or that others can change.
            "const T = { a: 'danger' }; T.b = x; classes('btn', { tone: T[y] })",
            "const T = { a: 'danger' }; T[y] = x; classes('btn', { tone: T[y] })",
            "const T = { a: 'danger' }; f(T); classes('btn', { tone: T[y] })",
            "const T = { a: 'danger' }; const U = T; U.a = x; classes('btn', { tone: T[y] })",
            "const T = { a: 'danger' }; Object.assign(T, x); classes('btn', { tone: T[y] })",
            "const T = ['danger']; T.push(x); classes('btn', { tone: T[y] })",
            "const T = { a: 'danger', ...x }; classes('btn', { tone: T[y] })",
            "const T = { a: 'danger', get b() { return x } }; classes('btn', { tone: T[y] })",
            "const T = { a: { b: x } }; classes('btn', { tone: T[y] })",
            "const T = { a: 'danger', b: x }; classes('btn', { tone: T.b })",
            // Functions with something unknown in one of their results.
            "const f = (x) => x; classes('btn', { tone: f(y) })",
            "const f = (x) => { if (x) return 'danger'; return x.y }; classes('btn', { tone: f(y) })",
            "const f = async () => 'danger'; classes('btn', { tone: f() })",
            "function* f() { return 'danger' } classes('btn', { tone: f() })",
            "function f() { return 'danger' } f = x; classes('btn', { tone: f() })",
            "function f(): { a: 1 } { return x } classes('btn', { tone: f() })",
            "const f = () => { return <i>it's</i>; return x }; const g = 'it'; classes('btn', { tone: f() })",
            "classes('btn', { tone: o.f('danger') })",
            "classes('btn', { tone: new f('danger') })",
            // Parameters with a call that cannot be read, or that is not seen.
            "function b(t) { return classes('btn', { tone: t }) } b('danger'); b(x)",
            "function b(t) { return classes('btn', { tone: t }) } b(...x)",
            "function b(t) { return classes('btn', { tone: t }) } b('danger'); x.map(b)",
            "export function b(t) { return classes('btn', { tone: t }) } b('danger')",
            "function b(t) { return classes('btn', { tone: t }) } b('danger'); export { b }",
            "function b(t) { t = x; return classes('btn', { tone: t }) } b('danger')",
            "const o = { b(t) { return classes('btn', { tone: t }) } }; b('danger')",
        ] {
            let (got, kept) = tone(&[("a.tsx", js)]);
            assert!(kept > 0 && !got.contains("ghost"), "{js}: {got} {kept}");
        }
    }

    #[test]
    fn values_from_other_files() {
        let button = |import: &str| format!("{import}; classes('btn', {{ tone: T[x] }})");
        let table = "export const T = { a: 'danger' };";
        let known = ("card both ghost lg sm".to_string(), 0);
        for (path, there, import) in [
            ("src/t.ts", table, "import { T } from './t'"),
            ("src/t.ts", table, "import { a, T } from './t.ts'"),
            ("t/index.js", table, "import X, { T } from '../t'"),
            (
                "src/t.ts",
                "const T = { a: 'danger' }; export { T }",
                "import { T } from './t'",
            ),
        ] {
            let b = button(import);
            let got = tone(&[("src/b.ts", &b), (path, there)]);
            assert_eq!(got, known, "{import} {there}");
        }
        let b = "import { f } from './t'; classes('btn', { tone: f(x) })";
        let there = "const T = { a: 'danger' }; export function f(k) { return T[k] }";
        assert_eq!(tone(&[("src/b.ts", b), ("src/t.ts", there)]), known);

        let b = button("import { T } from './t'");
        for (path, there) in [
            ("src/t.ts", "const T = { a: 'danger' };"),
            ("src/t.ts", "export const T = { a: 'danger', b: x };"),
            ("src/u.ts", table),
            ("src/t.vue", table),
        ] {
            let got = tone(&[("src/b.ts", &b), (path, there)]);
            assert!(got.1 > 0, "{path} {there}");
        }
        // Somebody else changes the table.
        for other in [
            "import { T } from './t'; T.b = x",
            "import * as t from './t'; t.T.b = x",
            "import { T as U } from './t'; U.b = x",
            "import { T } from './t'; f(T)",
        ] {
            let got = tone(&[("src/b.ts", &b), ("src/t.ts", table), ("src/c.ts", other)]);
            assert!(got.1 > 0, "{other}");
        }
        let got = tone(&[
            ("src/b.ts", &b),
            ("src/t.ts", table),
            ("src/c.ts", "import { T } from './t'; f(T.a)"),
        ]);
        assert_eq!(got, known);
    }

    #[test]
    fn class_strings_are_followed() {
        let known = ("card both ghost lg sm".to_string(), 0);
        for (path, text) in [
            (
                "a.tsx",
                "const c = on ? 'btn danger' : 'btn'; <b className={c}>",
            ),
            (
                "a.tsx",
                "const c = 'btn danger'; <b className={c}>; <i className={`x ${c}`}>",
            ),
            (
                "a.tsx",
                "const T = { a: 'btn danger' }; <b className={T[x]}>",
            ),
            (
                "a.tsx",
                "const f = (on) => on ? 'btn danger' : 'btn'; <b className={f(x)}>",
            ),
            (
                "a.tsx",
                "const T = { a: 'danger' }; <b className={`btn ${T[x]}`}>",
            ),
            ("a.js", "const c = 'btn danger'; e.className = c"),
            (
                "a.js",
                "const T = { a: 'danger' }; e.className = 'btn ' + T[x]",
            ),
            (
                "a.tsx",
                "import clsx from 'clsx'; <b className={clsx('btn', on && 'danger', { plain: x }, ['a'])}>",
            ),
            (
                "a.tsx",
                "import { clsx } from 'clsx'; const c = clsx('btn', { danger: on }); <b className={c}>",
            ),
        ] {
            assert_eq!(tone(&[(path, text)]), known, "{text}");
        }
        for text in [
            // The string also goes somewhere else.
            "const c = 'btn danger'; <b className={c}>; f(c)",
            "const c = 'btn danger'; <b className={c}>; <i className={c + x}>",
            "export const c = 'btn danger'; <b className={c}>",
            "const c = 'btn danger'; const d = c + x; <b className={c}>; f(d)",
            "const c = 'btn danger'; <b className={c}>; <I c={c} />",
            "import clsx from 'clsx'; <b className={clsx('btn', 'danger', x)}>",
            "import clsx from 'clsx'; <b className={clsx('btn', 'danger', ...x)}>",
            "import clsx from 'clsx'; <b className={clsx('btn', { danger: a, [x]: b })}>",
            "import clsx from './clsx'; <b className={clsx('btn', 'danger')}>",
            "<b className={clsx('btn', 'danger')}>",
        ] {
            let (got, kept) = tone(&[("a.tsx", text)]);
            assert!(kept > 0 && !got.contains("ghost"), "{text}: {got} {kept}");
        }
        // Adding to the classes of any element.
        let html = ("a.html", "<b class='btn danger'>");
        for js in [
            "const T = { a: 'danger' }; e.classList.add(T[x])",
            "const T = { a: 'danger' }; e.classList.toggle(T[x], on)",
            "const T = { a: 'danger' }; e.className += ' ' + T[x]",
            "const t = 'danger'; e.setAttribute('class', t)",
        ] {
            assert_eq!(tone(&[html, ("b.js", js)]), known, "{js}");
        }
        for js in [
            "e.classList.add(...x)",
            "const T = { a: x }; e.classList.add(T[y])",
            "e.className += `${x}`",
        ] {
            assert_eq!(tone(&[html, ("b.js", js)]).1, 1, "{js}");
        }
        // `false` may be the name of a value after all.
        let recipe = "@recipe sw { @axis on(true, false, maybe) default(true); \
                      @variant on(false) {} @variant on(maybe) {} }";
        let source = |path: &str, text: &str| Source {
            path: path.into(),
            text: text.into(),
        };
        let left_out = |js: &str| {
            let options = Options {
                prune: Some(Prune {
                    files: vec![source("a.js", js)],
                    keep: vec![],
                }),
                ..Options::default()
            };
            let c = compile(&[source("r.ubis.css", recipe)], &options);
            let values = c.pruned.unwrap().values;
            values
                .into_iter()
                .map(|v| v.2)
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(left_out("classes('sw')"), "false maybe");
        assert_eq!(left_out("classes('sw', { on: a && b === 'x' })"), "maybe");
        assert_eq!(left_out("const o = !x; classes('sw', { on: o })"), "maybe");
    }

    #[test]
    fn hostile_scripts_end() {
        for (piece, end) in [
            ("const a = ", ""),
            ("classes('btn', { tone: ", ""),
            ("`${", ""),
            ("(a, ", ""),
            ("{ a, ", ""),
            ("const t = t; classes('btn', { tone: t });\n", ""),
            ("const f = (t) => f(t) + ", "'x'"),
            ("/* t", ""),
            ("<b className={t} t={t} ", ">"),
            ("t.t[t] = {t} ", ""),
            ("é'\\", ""),
        ] {
            let js = format!("{}{end}", piece.repeat(3000));
            let start = std::time::Instant::now();
            tone(&[("a.tsx", &js), ("b.tsx", &format!("const t = 'x'; {js}"))]);
            let took = start.elapsed();
            assert!(
                took < std::time::Duration::from_secs(8),
                "{piece}: {took:?}"
            );
        }
        // Each name stands for two others.
        let chain: String = (0..40)
            .map(|i| format!("const a{i} = on ? a{} : a{}; ", i + 1, i + 2))
            .collect();
        tone(&[("a.js", &format!("{chain} classes('btn', {{ tone: a0 }})"))]);
    }
}
