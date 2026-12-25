//! Which file uses what from which other file.

use super::Values;
use super::code::*;
use super::lexer::*;
use super::roles::*;
use crate::names::origins;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Taken {
    /// `import { a as b }`: the name there, and here.
    Names(Vec<(String, String)>),
    /// `export { a as b } from`
    Passed(Vec<(String, String)>),
    /// `export * from`
    All,
    /// `import * as a from`
    Space(String),
    /// `const A = lazy(() => import("./a"))`
    Later(String),
    Unknown,
}

#[derive(Clone, Debug)]
pub(super) struct Link {
    pub file: usize,
    pub taken: Taken,
}

/// What an exported name is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Export {
    /// The variable of this name.
    Name(String),
    /// The expression here.
    Value(usize),
    /// The file is a component.
    Component,
}

#[derive(Default)]
pub(super) struct Links {
    /// By the file they certainly lead to.
    to: HashMap<usize, Vec<Rc<Link>>>,
    /// Those that lead to a package or cannot be resolved, by the name they
    /// import, and by the last part of where from.
    names: HashMap<String, Vec<Rc<Link>>>,
    ends: HashMap<String, Vec<Rc<Link>>>,
    /// `import(`./icons/${name}.js`)`: whatever starts like this.
    open: Vec<String>,
}

/// The last part of a path without its ending, in small letters.
fn stem(path: &str) -> String {
    let path = path.split(['?', '!']).next().unwrap_or("");
    let path = path.trim_end_matches('/');
    let last = path.rsplit('/').next().unwrap_or("");
    let last = last.split('.').find(|p| !p.is_empty()).unwrap_or("");
    let last = last.trim_start_matches(['@', '#', '$', '~']);
    last.to_lowercase()
}

impl Values<'_> {
    pub(super) fn links(&self) -> &Links {
        self.links.get_or_init(|| {
            let mut out = Links::default();
            for f in 0..self.files.len() {
                if let Some(code) = self.code(f) {
                    self.collect(f, &code, &mut out);
                }
            }
            out
        })
    }

    fn collect(&self, file: usize, code: &File, out: &mut Links) {
        let t = self.tokens(file, code);
        let mut add = |spec: &str, taken: Taken| {
            let names = match &taken {
                Taken::Names(n) | Taken::Passed(n) => n.as_slice(),
                _ => &[],
            };
            let targets = self.targets(file, spec);
            let link = Rc::new(Link {
                file,
                taken: taken.clone(),
            });
            for to in &targets {
                out.to.entry(*to).or_default().push(link.clone());
            }
            if targets.is_empty() {
                for (name, _) in names {
                    out.names
                        .entry(name.clone())
                        .or_default()
                        .push(link.clone());
                }
                out.ends.entry(stem(spec)).or_default().push(link);
            }
        };
        let mut open: Vec<String> = Vec::new();
        for (i, token) in t.all().iter().enumerate() {
            if t.text(i) == "("
                && matches!(t.before(i, 1), "import" | "require")
                && t.kind(i + 1) != Some(Kind::Text)
                && t.text(i + 1) != ")"
            {
                // Up to the first thing that is not written.
                let start = match (t.text(i + 1), t.all().get(i + 2)) {
                    ("`", Some(c)) if c.kind == Kind::Chunk => &t.src[c.start..c.end],
                    _ => "",
                };
                open.push(self.folder(file, start));
            }
            if token.kind != Kind::Text {
                continue;
            }
            let spec = &t.src[token.start + 1..token.end - 1];
            match t.before(i, 1) {
                "from" => {
                    for taken in statement(&t, i - 1) {
                        add(spec, taken);
                    }
                }
                "(" => match t.before(i, 2) {
                    "import" => add(spec, later(&t, i)),
                    "require" => add(spec, Taken::Unknown),
                    "glob" | "globEager" => open.push(self.folder(file, spec)),
                    _ => {}
                },
                "[" | "," => {
                    let around = code.around(i);
                    if around.is_some_and(|o| t.text(o) == "[" && t.before(o, 2) == "glob") {
                        open.push(self.folder(file, spec));
                    }
                }
                _ => {}
            }
        }
        out.open.append(&mut open);
    }

    /// Where the files that a path with a variable part can mean begin.
    fn folder(&self, file: usize, start: &str) -> String {
        let fixed = start.split('*').next().unwrap_or("");
        let fixed = fixed.rfind('/').map_or("", |p| &fixed[..p]);
        if fixed.starts_with('.') {
            return origins(&self.files[file].path, fixed)
                .into_iter()
                .next()
                .unwrap_or_default();
        }
        // An alias: only what comes after it is known.
        fixed.split_once('/').map_or("", |p| p.1).to_string()
    }

    /// The scanned files that an import can mean. None for a package.
    pub(super) fn targets(&self, file: usize, spec: &str) -> Vec<usize> {
        let spec = spec.split('?').next().unwrap_or("");
        if spec.starts_with('.') {
            let there = origins(&self.files[file].path, spec);
            return there
                .iter()
                .find_map(|p| self.paths.get(p))
                .copied()
                .into_iter()
                .collect();
        }
        // `@/lib/tones`: no package can be called like that.
        let alias = ["@/", "~/", "#/", "$lib/", "src/", "/"];
        let Some(rest) = alias.iter().find_map(|a| spec.strip_prefix(a)) else {
            return Vec::new();
        };
        if rest.is_empty() {
            return Vec::new();
        }
        let lib = spec.starts_with("$lib/");
        let rest = if lib {
            format!("lib/{rest}")
        } else {
            rest.to_string()
        };
        let ends = origins("x", &format!("./{rest}"));
        let mut out: Vec<usize> = ends
            .iter()
            .flat_map(|e| self.suffixes().get(e.as_str()).into_iter().flatten())
            .copied()
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Files by every end of their path.
    fn suffixes(&self) -> &HashMap<String, Vec<usize>> {
        self.ends.get_or_init(|| {
            let mut out: HashMap<String, Vec<usize>> = HashMap::new();
            for (i, f) in self.files.iter().enumerate() {
                let path = f.path.replace('\\', "/");
                let cuts = path.match_indices('/').map(|(p, _)| p + 1).chain([0]);
                for cut in cuts.collect::<Vec<_>>().into_iter().rev().take(12) {
                    out.entry(path[cut..].to_string()).or_default().push(i);
                }
            }
            out
        })
    }

    /// What may import this name from this file. `None` when that cannot be
    /// told, because files are loaded by a name that is computed.
    pub(super) fn importers(&self, file: usize, name: &str) -> Option<Vec<Rc<Link>>> {
        let links = self.links();
        let path = self.files[file].path.replace('\\', "/");
        let loaded = |o: &String| path.starts_with(o) || path.contains(&format!("/{o}"));
        if links.open.iter().any(loaded) {
            return None;
        }
        let mut out: Vec<Rc<Link>> = links.to.get(&file).cloned().unwrap_or_default();
        if name != "default" {
            out.extend(links.names.get(name).into_iter().flatten().cloned());
        }
        let parts: HashSet<String> = path.split('/').map(stem).collect();
        for part in parts.iter().map(String::as_str).chain([""]) {
            for link in links.ends.get(part).into_iter().flatten() {
                let named = matches!(&link.taken, Taken::Names(_) | Taken::Passed(_));
                if !named || name == "default" {
                    out.push(link.clone());
                }
            }
        }
        Some(out)
    }

    /// What a file exports by this name, and from which file it comes.
    pub(super) fn exported(
        &self,
        file: usize,
        name: &str,
        depth: usize,
    ) -> Option<(usize, Export)> {
        if depth > 8 {
            return None;
        }
        let code = self.code(file)?;
        let component = [Language::Vue, Language::Svelte, Language::Astro];
        if name == "default" && component.contains(&code.language) {
            return Some((file, Export::Component));
        }
        let t = self.tokens(file, &code);
        let mut stars = Vec::new();
        for &at in code.words("export") {
            let Some(i) = code.token_at(at).filter(|i| t.text(*i) == "export") else {
                continue;
            };
            let word = |k: usize| t.text(i + k);
            let own = |k: usize| Some((file, Export::Name(word(k).to_string())));
            match word(1) {
                "default" if name == "default" => {
                    let skip = usize::from(word(2) == "async");
                    if word(2 + skip) == "function" && word(4 + skip) == "(" {
                        return own(3 + skip);
                    }
                    let next = t.all().get(i + 2)?;
                    let last =
                        matches!(word(3), ";" | "") || t.all().get(i + 3).is_none_or(|t| t.line);
                    if next.kind == Kind::Word && last {
                        return own(2);
                    }
                    return Some((file, Export::Value(next.start)));
                }
                "const" | "let" | "var" if word(2) == name => return own(2),
                "function" | "enum" if word(2) == name => return own(2),
                "async" | "const" if word(3) == name => return own(3),
                "{" => {
                    let close = code.close(i + 1)?;
                    let from = (t.text(close + 1) == "from").then_some(close + 2);
                    for (there, here) in listed(&t, i + 1, close) {
                        if here != name {
                            continue;
                        }
                        let Some(from) = from else {
                            return Some((file, Export::Name(there)));
                        };
                        let spec = t.all().get(from)?;
                        let spec = &t.src[spec.start + 1..spec.end - 1];
                        return match self.targets(file, spec)[..] {
                            [to] => self.exported(to, &there, depth + 1),
                            _ => None,
                        };
                    }
                }
                "*" if word(2) == "from" && name != "default" => {
                    let spec = t.all().get(i + 3)?;
                    stars.push(&t.src[spec.start + 1..spec.end - 1]);
                }
                _ => {}
            }
        }
        let mut found = None;
        for spec in stars {
            for to in self.targets(file, spec) {
                if let Some(e) = self.exported(to, name, depth + 1) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(e);
                }
            }
        }
        found
    }
}

/// `{ a, b as c, type D }`: each name there and here.
fn listed(t: &Tokens, open: usize, close: usize) -> Vec<(String, String)> {
    let name = |i: usize| {
        let t2 = t.all()[i];
        t.src[t2.start..t2.end]
            .trim_matches(['"', '\''])
            .to_string()
    };
    let mut out = Vec::new();
    let mut i = open + 1;
    while i < close {
        if t.text(i) == "type" && !matches!(t.text(i + 1), "," | "}" | "as") {
            i += 1;
        }
        if t.text(i + 1) == "as" && i + 2 < close {
            out.push((name(i), name(i + 2)));
            i += 4;
        } else {
            if t.text(i) != "," {
                out.push((name(i), name(i)));
            }
            i += 2;
        }
    }
    out
}

/// What the statement takes whose `from` is at this place.
pub(super) fn statement(t: &Tokens, from: usize) -> Vec<Taken> {
    let unknown = vec![Taken::Unknown];
    let Some(last) = from.checked_sub(1) else {
        return unknown;
    };
    let import = |i: usize| {
        // The place after `import` or `import type`.
        t.before(i, 1) == "import" || (t.before(i, 1) == "type" && t.before(i, 2) == "import")
    };
    let default = |i: usize| ("default".to_string(), t.text(i).to_string());
    match t.text(last) {
        "}" => {
            let Some(open) = t.open_of(last) else {
                return unknown;
            };
            let mut names = listed(t, open, last);
            let export = t.before(open, 1) == "export"
                || (t.before(open, 1) == "type" && t.before(open, 2) == "export");
            if export {
                return vec![Taken::Passed(names)];
            }
            if t.before(open, 1) == "," && open >= 2 && import(open - 2) {
                names.push(default(open - 2));
            } else if !import(open) {
                return unknown;
            }
            vec![Taken::Names(names)]
        }
        "*" if t.before(last, 1) == "export" => vec![Taken::All],
        name if t.before(last, 1) == "as" && t.before(last, 2) == "*" => {
            let space = Taken::Space(name.to_string());
            let star = last - 2;
            if import(star) {
                vec![space]
            } else if t.before(star, 1) == "," && star >= 2 && import(star - 2) {
                vec![space, Taken::Names(vec![default(star - 2)])]
            } else {
                unknown
            }
        }
        _ if import(last) => vec![Taken::Names(vec![default(last)])],
        _ => unknown,
    }
}

/// `const A = lazy(() => import("./a"))`, with the text at this place.
fn later(t: &Tokens, i: usize) -> Taken {
    let Some(import) = i.checked_sub(2) else {
        return Taken::Unknown;
    };
    let plain = t.text(i + 1) == ")" && matches!(t.text(i + 2), ")" | ",");
    let head: Vec<&str> = (1..=5).map(|n| t.before(import, n)).collect();
    let [arrow, close, open, call, name] = head[..] else {
        return Taken::Unknown;
    };
    if !plain
        || (arrow, close, open, call) != ("=>", ")", "(", "(")
        || !["lazy", "dynamic", "defineAsyncComponent"].contains(&name)
    {
        return Taken::Unknown;
    }
    let skip = if t.before(import, 6) == "." { 8 } else { 6 };
    if t.before(import, skip) == "=" && t.before(import, skip + 2) == "const" {
        return Taken::Later(t.before(import, skip + 1).to_string());
    }
    Taken::Unknown
}
