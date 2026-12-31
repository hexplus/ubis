//! CSS Modules: which names a file exports, and whether scripts use others.

use crate::files;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use ubis_analysis::diagnostic::suggest;
use ubis_analysis::imports::Linked;
use ubis_analysis::{Diagnostic, Severity, Source};
use ubis_compiler::clean;
use ubis_markup::values::Values;
use ubis_syntax::{Declaration, Item, Kind, Sheet, Span, Token, parse};

pub const ENDING: &str = ".module.css";

/// What a file gives to scripts.
#[derive(Debug, Default, PartialEq)]
pub struct Names {
    /// Classes, IDs, animations and values, and where each is first.
    pub local: BTreeMap<String, Span>,
    /// Only written as `:global(.name)`, which is not exported.
    pub global: HashSet<String>,
    /// Names that some compilers export, such as areas of a grid.
    maybe: HashSet<String>,
}

/// At-rules of tools that can make classes which are written nowhere, or bring
/// them from other files.
const MAKERS: [&str; 16] = [
    "import",
    "use",
    "forward",
    "include",
    "mixin",
    "define-mixin",
    "extend",
    "each",
    "for",
    "while",
    "if",
    "plugin",
    "config",
    "source",
    "tailwind",
    "reference",
];

/// Properties with names in their values that a compiler may rename.
const NAMING: [&str; 7] = [
    "grid",
    "container",
    "animation",
    "counter",
    "view-",
    "anchor",
    "position-",
];

/// `None` if there may be more names than those that are written.
pub fn names(text: &str) -> Option<Names> {
    let sheet = parse(text);
    let mut out = Names::default();
    let fine = out.items(text, &sheet, &sheet.items);
    out.global.retain(|n| !out.local.contains_key(n));
    fine.then_some(out)
}

impl Names {
    fn add(&mut self, name: &str, span: Span) {
        self.local.entry(name.to_string()).or_insert(span);
    }

    fn items(&mut self, text: &str, sheet: &Sheet, items: &[Item]) -> bool {
        items.iter().all(|item| match item {
            Item::Style(r) => {
                let prelude = &sheet.tokens[r.prelude_tokens.clone()];
                let plain = r.prelude.of(text).trim();
                if plain == ":export" || plain.starts_with(":import") {
                    for i in &r.items {
                        if let Item::Declaration(d) = i {
                            self.add(d.name_span.of(text), d.name_span);
                        }
                    }
                    return true;
                }
                self.selector(prelude) && self.items(text, sheet, &r.items)
            }
            Item::At(r) => {
                let prelude = &sheet.tokens[r.prelude_tokens.clone()];
                match r.name.as_str() {
                    n if MAKERS.contains(&n) => return false,
                    "keyframes" | "-webkit-keyframes" | "-moz-keyframes" => {
                        if let Some((name, span)) = prelude.iter().find_map(named) {
                            self.add(name, span);
                        }
                        // `from` and `50%` are no classes.
                        return true;
                    }
                    // `@value a: red;` and `@value a, b as c from "d";`
                    "value" => {
                        let end = prelude.iter().position(|t| t.kind == Kind::Colon);
                        for t in &prelude[..end.unwrap_or(prelude.len())] {
                            match &t.kind {
                                Kind::Ident(n) if end.is_some() || n != "from" && n != "as" => {
                                    self.add(n, t.span);
                                }
                                _ => {}
                            }
                        }
                    }
                    "scope" => return self.selector(prelude) && self.items(text, sheet, &r.items),
                    "media" | "supports" | "layer" => {}
                    _ => {
                        let names = prelude.iter().filter_map(named);
                        self.maybe.extend(names.map(|n| n.0.to_string()));
                    }
                }
                self.items(text, sheet, &r.items)
            }
            Item::Declaration(d) => {
                if NAMING.iter().any(|p| d.name.starts_with(p)) {
                    let value = sheet.tokens[d.value_tokens.clone()].iter();
                    let names = value.filter_map(named);
                    self.maybe.extend(names.map(|n| n.0.to_string()));
                }
                true
            }
            // Whatever a tool or a browser makes of it.
            Item::Invalid(i) => i
                .span
                .of(text)
                .trim_matches([';', ' ', '\n', '\r'])
                .is_empty(),
        })
    }

    /// The names in a selector, or in the prelude of `@scope`.
    fn selector(&mut self, tokens: &[Token]) -> bool {
        // Inside of `:global(…)`, or behind `:global` in the same selector.
        let mut within: Vec<bool> = Vec::new();
        let mut behind = false;
        for (i, t) in tokens.iter().enumerate() {
            let before = |n: usize| i.checked_sub(n).map(|i| &tokens[i].kind);
            let colon = before(1) == Some(&Kind::Colon) && before(2) != Some(&Kind::Colon);
            let global = within.last().copied().unwrap_or(behind);
            match &t.kind {
                Kind::Function(f) => within.push(match f.as_str() {
                    "global" if colon => true,
                    "local" if colon => false,
                    _ => global,
                }),
                Kind::Open(_) => within.push(global),
                Kind::Close(_) => {
                    within.pop();
                }
                Kind::Comma if within.is_empty() => behind = false,
                Kind::Ident(n) if colon && n == "global" => behind = true,
                Kind::Ident(n) if colon && n == "local" => behind = false,
                Kind::Ident(n) if before(1) == Some(&Kind::Delim('.')) => {
                    if global {
                        self.global.insert(n.clone());
                    } else {
                        self.add(n, t.span);
                    }
                }
                Kind::Hash(n, true) if !global => self.add(n, t.span),
                // `.a-$(b)` and `.#{$a}` of other languages.
                Kind::Delim('$' | '%' | '@' | '#') | Kind::Bad => return false,
                _ => {}
            }
        }
        true
    }

    /// Does the file certainly not export this?
    fn lacks(&self, name: &str) -> bool {
        let camel = |n: &String| n != name && n.contains(['-', '_']) && camel(n) == camel_of(name);
        // Lightning CSS can export custom properties.
        !name.starts_with("--")
            && !self.local.contains_key(name)
            && !self.maybe.contains(name)
            && !self.local.keys().any(camel)
    }
}

/// What tools can be told to call `a-b`: `aB`.
pub(crate) fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in name.chars() {
        if c == '-' || c == '_' {
            up = !out.is_empty();
        } else if std::mem::take(&mut up) {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    // Some also begin with a small letter.
    camel_of(&out)
}

pub(crate) fn camel_of(name: &str) -> String {
    let mut c = name.chars();
    let first = c.next().map(|f| f.to_lowercase().to_string());
    first.unwrap_or_default() + c.as_str()
}

fn named(t: &Token) -> Option<(&str, Span)> {
    match &t.kind {
        Kind::Ident(n) | Kind::String(n) => Some((n, t.span)),
        _ => None,
    }
}

/// One that a script or another one uses.
struct Module<'a> {
    path: &'a str,
    /// Its place in the list of all sources.
    source: usize,
    names: &'a Names,
}

/// The stylesheets of a project that are CSS Modules.
pub(crate) struct Modules<'a> {
    by_path: HashMap<&'a str, (usize, Option<Names>)>,
}

impl<'a> Modules<'a> {
    fn new(linked: &'a Linked) -> Self {
        let all = linked.sources.iter().enumerate();
        let ours = all.filter(|(_, s)| s.path.ends_with(ENDING));
        let read = |(i, s): (usize, &'a Source)| (s.path.as_str(), (i, names(&s.text)));
        Modules {
            by_path: ours.map(read).collect(),
        }
    }

    fn get(&self, path: &str) -> Option<Module<'_>> {
        let (path, (source, names)) = self.by_path.get_key_value(path)?;
        Some(Module {
            path,
            source: *source,
            names: names.as_ref()?,
        })
    }

    /// What an address in a file leads to. For one with a short name for a
    /// directory, such as `@/ui/a.module.css`, the only file that ends so.
    fn find(&self, from: &str, address: &str) -> Option<Module<'_>> {
        if address.starts_with('.') {
            let dir = Path::new(from).parent()?;
            return self.get(&files::display(&clean(&dir.join(address))));
        }
        let (_, rest) = address.split_once('/')?;
        let end = format!("/{rest}");
        let mut found = self
            .by_path
            .keys()
            .filter(|p| p.ends_with(&end) || **p == rest);
        let one = found.next()?;
        found.next().is_none().then(|| self.get(one))?
    }

    /// `composes: a b from "./c.module.css", d`
    fn composes(
        &self,
        source: usize,
        file: &Source,
        sheet: &Sheet,
        d: &Declaration,
        out: &mut Vec<Diagnostic>,
    ) {
        let space = |t: &&Token| !matches!(t.kind, Kind::Whitespace | Kind::Comment);
        let all = sheet.tokens[d.value_tokens.clone()].iter();
        let tokens: Vec<&Token> = all.filter(space).collect();
        for part in tokens.split(|t| t.kind == Kind::Comma) {
            let (names, there) = match part {
                [names @ .., from, last] if from.kind == Kind::Ident("from".into()) => {
                    match &last.kind {
                        Kind::String(a) if a.ends_with(ENDING) => (names, self.find(&file.path, a)),
                        // `from global`
                        _ => continue,
                    }
                }
                names => (names, self.get(&file.path)),
            };
            let Some(there) = there else { continue };
            for t in names {
                // Not `global(a)`, nor what a tool puts in.
                let Kind::Ident(name) = &t.kind else { break };
                if there.names.lacks(name) {
                    let what = format!("`composes: {}`", t.span.of(&file.text));
                    out.push(missing(&what, name, source, t.span, &there));
                }
            }
        }
    }
}

/// Names in scripts that a CSS Module does not have (UB5002). `first` is the
/// place of the first of these files in the list of all.
pub fn used(linked: &Linked, markup: &[Source], first: usize, out: &mut Vec<Diagnostic>) {
    let modules = Modules::new(linked);
    if modules.by_path.is_empty() {
        return;
    }
    let values = Values::new(markup);
    for (i, file) in markup.iter().enumerate() {
        for m in values.members(i, ENDING) {
            let Some(there) = modules.find(&file.path, &m.module) else {
                continue;
            };
            if there.names.lacks(&m.name) {
                let what = format!("`{}`", m.shown);
                out.push(missing(&what, &m.name, first + i, m.span, &there));
            }
        }
    }
}

/// Names after `composes` that a CSS Module does not have (UB5002).
pub fn composed(linked: &Linked) -> Vec<Diagnostic> {
    let modules = Modules::new(linked);
    let mut out = Vec::new();
    for (i, s) in linked.sources.iter().enumerate() {
        if s.path.ends_with(ENDING) {
            let mut list = Vec::new();
            declarations(&linked.sheets[i].items, &mut list);
            for d in list {
                modules.composes(i, s, &linked.sheets[i], d, &mut out);
            }
        }
    }
    out
}

fn declarations<'s>(items: &'s [Item], out: &mut Vec<&'s Declaration>) {
    for i in items {
        match i {
            Item::Style(r) => declarations(&r.items, out),
            Item::At(r) => declarations(&r.items, out),
            Item::Declaration(d) if d.name == "composes" || d.name == "compose-with" => out.push(d),
            _ => {}
        }
    }
}

fn missing(what: &str, name: &str, source: usize, span: Span, there: &Module) -> Diagnostic {
    let m = format!("{what}: `{}` has no class `{name}`", there.path);
    let d = Diagnostic::new("UB5002", Severity::Warning, m, source, span).possible();
    if there.names.global.contains(name) {
        let help = "it is only there as `:global`, which is not exported: write the name itself";
        return d.help(help);
    }
    let known = &there.names.local;
    let d = suggest(d, name, known.keys().map(String::as_str));
    match d.typo.as_ref().and_then(|(_, k)| known.get(k)) {
        Some(at) => d.label(there.source, *at, "this one is there"),
        None => d.help("the element gets no class, or one called `undefined`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(css: &str) -> String {
        names(css).map_or("?".into(), |n| {
            n.local.into_keys().collect::<Vec<_>>().join(" ")
        })
    }

    /// As postcss-modules 9 says; `tests/browser/modules.test.mjs` compares more.
    #[test]
    fn what_is_exported() {
        for (css, expected) in [
            (".a .b #c > .d-e{}", "a b c d-e"),
            (":global(.a) .b{}", "b"),
            (":global .a :local .b, .c{}", "b c"),
            (":global{.a{}}", "a"),
            (".a{& .b{} :global(.c) &{} :global .d{}}", "a b"),
            ("@keyframes spin{from{}} .a{}", "a spin"),
            ("@value x: red; @value y, z as w from './o.css';", "w x y z"),
            (":export{ k: v; twoWords: b }", "k twoWords"),
            (".a:not(.b):is(.c, :global(.d)){}", "a b c"),
            (".\\31 a{} .a\\:b{}", "1a a:b"),
            ("@scope (.b) to (.c){.d{}}", "b c d"),
            ("[class~=x].a{} .b{--y:.z}", "a b"),
            ("@import './b.css'; .a{}", "?"),
            (".a-$(b){}", "?"),
            (".a{", "a"),
        ] {
            let sorted = |s: &str| {
                let mut l: Vec<_> = s.split(' ').map(str::to_string).collect();
                l.sort();
                l
            };
            assert_eq!(sorted(&local(css)), sorted(expected), "{css}");
        }
    }

    #[test]
    fn what_is_certainly_not_there() {
        let n = names(".card-title{grid-area: main} .B_c{}").unwrap();
        for there in ["card-title", "cardTitle", "CardTitle", "main", "bC"] {
            assert!(!n.lacks(there), "{there}");
        }
        assert!(n.lacks("title") && n.lacks("card") && n.lacks("cardtitle"));
    }
}
