//! Every place where a project writes a name: classes, IDs, custom properties
//! and animations, in styles, markup and scripts. A place is certain, or it
//! only may be one, and then it says why.

use crate::discover::Found;
use crate::files;
use crate::fix::{Change, apply, generated};
use crate::modules::{ENDING, camel};
use crate::origins::Origins;
use crate::site::{only, without};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use ubis_analysis::Source;
use ubis_compiler::{clean, escape};
use ubis_markup::values::{Text, Values};
use ubis_markup::{Given, classes, embedded, scan, script, tags};
use ubis_syntax::{Declaration, Item, Kind, Sheet, Span, Token, lex, locate, parse};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Space {
    Class,
    Id,
    Property,
    Animation,
}

/// What a name stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub space: Space,
    pub name: String,
    /// The CSS Module, or the component with its own styles, that it is of.
    home: Option<Home>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Home {
    Module(usize),
    Component(usize),
}

#[derive(Clone, Debug)]
pub struct Place {
    pub source: usize,
    pub span: Span,
    /// In a selector, or where the value or the frames are given.
    pub definition: bool,
    /// Why this may be something else. `None` if it is certain.
    pub doubt: Option<String>,
    form: Form,
}

impl Place {
    /// Only a part of the name stands here, or something that gives it.
    pub fn partial(&self) -> bool {
        self.form == Form::Fixed
    }

    pub(crate) fn form(&self) -> Form {
        self.form
    }

    /// Something in markup that is certain.
    pub(crate) fn plain(source: usize, span: Span) -> Place {
        Place {
            source,
            span,
            definition: false,
            doubt: None,
            form: Form::Plain,
        }
    }
}

/// How a name is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// As an identifier of CSS.
    Css,
    /// As it is, in a string or an attribute.
    Plain,
    /// `class:name`, with or without a value.
    Toggle,
    /// The name of a property in a script: `{ name: on }`
    Key,
    /// `styles.name` or `styles["name"]`
    Member,
    /// The same, where a tool made `aB` of `a-b`.
    Camel,
    /// Only a part of the name, or something that gives it.
    Fixed,
}

struct Entry {
    space: Space,
    name: String,
    /// The CSS Module that the name is of.
    module: Option<usize>,
    /// In styles that are for one component alone.
    own: bool,
    place: Place,
}

/// A part of a file in which names may be written.
struct Rough {
    source: usize,
    span: Span,
    before: bool,
    after: bool,
    what: &'static str,
}

/// `[class^="btn-"]`
struct Pattern {
    source: usize,
    span: Span,
    space: Space,
    how: char,
    value: String,
}

/// Declarations of a rule that are shown.
const LINES: usize = 12;

/// A rule with what is around it, for people to read.
pub struct Rule {
    pub span: Span,
    pub text: String,
}

/// What a new name changes.
#[derive(Debug, Default)]
pub struct Renamed {
    pub edits: Vec<Edit>,
    /// What stays as it is, and why somebody should look at it.
    pub left: Vec<(usize, Span, String)>,
    pub notes: Vec<String>,
}

impl Renamed {
    /// The files with all of the edits.
    pub fn changes(&self, index: &Index) -> Vec<Change> {
        let mut files: BTreeMap<usize, Vec<(Span, String)>> = BTreeMap::new();
        for e in &self.edits {
            let list = files.entry(e.source).or_default();
            list.push((e.span, e.text.clone()));
        }
        let change = |(source, mut edits): (usize, Vec<(Span, String)>)| {
            let s = &index.sources[source];
            edits.sort_by_key(|e| e.0.start);
            let mut end = 0;
            edits.retain(|(span, _)| {
                let after = span.start >= end;
                end = end.max(span.end);
                after
            });
            Change {
                path: s.path.clone(),
                old: s.text.clone(),
                new: apply(&s.text, &edits),
                edits,
            }
        };
        files.into_iter().map(change).collect()
    }
}

#[derive(Debug)]
pub struct Edit {
    pub source: usize,
    pub span: Span,
    pub text: String,
    /// Why this may be wrong. `None` if it is certain.
    pub doubt: Option<String>,
}

pub struct Index {
    pub sources: Vec<Source>,
    entries: Vec<Entry>,
    by_name: HashMap<(Space, String), Vec<usize>>,
    rough: Vec<Rough>,
    patterns: Vec<Pattern>,
    /// Properties in scripts that may be classes.
    keys: HashMap<String, Vec<(usize, Span, Form)>>,
    /// Names from which a framework makes others, as `fade-enter` of `fade`.
    begins: Vec<(usize, Span)>,
    /// Places that may take any name of a CSS Module.
    open: Vec<(usize, Span, usize)>,
    /// Classes that come from recipes, and where.
    recipes: Vec<(String, usize, Span)>,
    /// `@theme` of Tailwind, which makes classes of names.
    themed: HashSet<String>,
    skipped: BTreeMap<String, usize>,
}

impl Index {
    /// `text` gives the files with recipes.
    pub fn new(found: Found, text: &dyn Fn(&Path) -> Option<String>) -> Index {
        let mut out = Index {
            sources: Vec::new(),
            entries: Vec::new(),
            by_name: HashMap::new(),
            rough: Vec::new(),
            patterns: Vec::new(),
            keys: HashMap::new(),
            begins: Vec::new(),
            open: Vec::new(),
            recipes: Vec::new(),
            themed: HashSet::new(),
            skipped: found.skipped,
        };
        let extended = found.extended.iter().filter_map(|p| {
            let path = files::display(p);
            text(p).map(|text| Source { path, text })
        });
        let css: Vec<Source> = found.css.into_iter().chain(extended).collect();
        let modules: HashMap<&str, usize> = css
            .iter()
            .enumerate()
            .filter(|(_, s)| s.path.ends_with(ENDING))
            .map(|(i, s)| (s.path.as_str(), i))
            .collect();
        for (i, s) in css.iter().enumerate() {
            let mut w = Styles {
                out: &mut out,
                source: i,
                path: &s.path,
                text: &s.text,
                module: s.path.ends_with(ENDING).then_some(i),
                own: false,
                modules: &modules,
            };
            w.sheet(&parse(&s.text));
        }
        out.markup(&found.markup, css.len(), &modules);
        out.sources = css;
        out.sources.extend(found.markup);
        // The same place can be found in more than one way.
        let mut seen = HashSet::new();
        out.entries
            .retain(|e| seen.insert((e.place.source, e.place.span.start, e.space)));
        for (i, e) in out.entries.iter().enumerate() {
            let key = (e.space, e.name.clone());
            out.by_name.entry(key).or_default().push(i);
        }
        out
    }

    fn add(&mut self, space: Space, name: &str, place: Place) {
        self.entries.push(Entry {
            space,
            name: name.into(),
            module: None,
            own: false,
            place,
        });
    }

    fn markup(&mut self, files: &[Source], first: usize, modules: &HashMap<&str, usize>) {
        // As in `site`: styles are blank for whoever reads the markup.
        let mut plain: Vec<Source> = Vec::with_capacity(files.len());
        for (i, f) in files.iter().enumerate() {
            if script(f) {
                plain.push(f.clone());
                continue;
            }
            let e = embedded(&f.text);
            let scoped = [".svelte", ".astro"].iter().any(|x| f.path.ends_with(x));
            let parts = e.sheets.iter().zip(&e.own);
            let parts = parts.map(|(s, own)| (only(&f.text, &[*s], ""), own.unwrap_or(scoped)));
            let inline = (!e.inline.is_empty()).then(|| (only(&f.text, &e.inline, "*{}"), false));
            for (text, own) in parts.chain(inline) {
                let mut w = Styles {
                    out: self,
                    source: first + i,
                    path: &f.path,
                    text: &text,
                    module: None,
                    own,
                    modules,
                };
                w.sheet(&parse(&text));
            }
            plain.push(Source {
                path: f.path.clone(),
                text: without(&f.text, &e.sheets),
            });
        }
        let values = Values::new(&plain);
        let mut given = Vec::new();
        for (i, f) in plain.iter().enumerate() {
            self.file(&values, i, f, first, modules, &mut given);
        }
        for k in values.properties(&given) {
            let name = k.span.of(&plain[k.file].text).to_string();
            let form = if k.member { Form::Member } else { Form::Key };
            let list = self.keys.entry(name).or_default();
            list.push((first + k.file, k.span, form));
        }
    }

    fn file(
        &mut self,
        values: &Values,
        index: usize,
        f: &Source,
        first: usize,
        modules: &HashMap<&str, usize>,
        given: &mut Vec<(usize, Span)>,
    ) {
        let (src, source) = (f.text.as_str(), first + index);
        let at = |source: usize, span: Span, form: Form| Place {
            source,
            span,
            definition: false,
            doubt: None,
            form,
        };
        let texts = values.texts(index);
        // In order, as the tokens are.
        let quoted = |span: Span| {
            let after = texts.partition_point(|t| t.span.start <= span.start);
            after > 0 && span.end <= texts[after - 1].span.end
        };
        let braces = [".svelte", ".astro"].iter().any(|e| f.path.ends_with(e));
        let mut reads = Vec::new();
        for e in scan(src, script(f)) {
            for (name, span) in &e.classes {
                self.add(Space::Class, name, at(source, *span, Form::Plain));
            }
            for (name, span) in &e.toggled {
                self.add(Space::Class, name, at(source, *span, Form::Toggle));
            }
            for c in classes(src, &e, braces).classes {
                if c.span.of(src) == c.name {
                    let form = match quoted(c.span) || e.mixed.iter().any(|m| within(c.span, *m)) {
                        true => Form::Plain,
                        false => Form::Key,
                    };
                    self.add(Space::Class, &c.name, at(source, c.span, form));
                }
            }
            given.extend(e.bound.iter().map(|(span, _)| (index, *span)));
            given.extend(e.mixed.iter().map(|span| (index, *span)));
            for (span, lists) in &e.bound {
                let read = values.read(index, *span, *lists);
                reads.extend(read.map(|r| (index, *span, r)));
            }
        }
        // Strings that become nothing but classes, by way of variables.
        for (file, start, end) in values.confined(&reads) {
            let span = Span::new(start, end);
            for (word, span) in words(values.text_of(file, span), start) {
                self.add(Space::Class, word, at(first + file, span, Form::Plain));
            }
        }

        // In JSX the values of attributes are strings too.
        let mut read = HashSet::new();
        for tag in tags(src, script(f)) {
            let moves = matches!(
                tag.name.of(src),
                "Transition" | "transition" | "TransitionGroup" | "transition-group"
            );
            for a in &tag.attrs {
                let name = a.name.of(src);
                // `<b style:--gap={n}>`, and `<Part --gap="1px">` of Svelte.
                let own = name.strip_prefix("style:").unwrap_or(name);
                let own = own.split('|').next().unwrap_or(own);
                if own.len() > 2 && own.starts_with("--") {
                    let start = a.name.start + (own.as_ptr() as usize - name.as_ptr() as usize);
                    let mut place = at(source, Span::new(start, start + own.len()), Form::Plain);
                    place.definition = true;
                    self.add(Space::Property, own, place);
                }
                // `fade` makes `fade-enter-active`, in Vue and in React.
                let prefix = moves && matches!(name, "name" | ":name" | "v-bind:name")
                    || name == "classNames";
                if let Given::Text(span) | Given::Code(span) = a.value
                    && prefix
                {
                    let inside = |t: &&Text| within(t.span, span);
                    let mut parts: Vec<Span> =
                        texts.iter().filter(inside).map(|t| t.span).collect();
                    if parts.is_empty() && !name.contains(':') {
                        parts.push(span);
                    }
                    self.begins.extend(parts.into_iter().map(|p| (source, p)));
                }
                let Given::Text(span) = a.value else { continue };
                read.insert(span.start);
                self.attribute(src, name, span, source);
            }
        }
        for t in texts.iter().filter(|t| !read.contains(&t.span.start)) {
            let text = t.span.of(src);
            let method = t.call.rsplit('.').next().unwrap_or("");
            let list = t.call.starts_with("classList.")
                && matches!(method, "add" | "remove" | "toggle" | "contains" | "replace");
            let whole = !t.before && !t.after && !text.contains('\\');
            match method {
                _ if !whole => {}
                "addClass"
                | "removeClass"
                | "toggleClass"
                | "hasClass"
                | "getElementsByClassName" => self.words(text, t.span.start, source),
                _ if list => self.words(text, t.span.start, source),
                "getElementById" => self.add(Space::Id, text, at(source, t.span, Form::Plain)),
                "setProperty" | "getPropertyValue" | "removeProperty" if text.starts_with("--") => {
                    self.add(Space::Property, text, at(source, t.span, Form::Plain));
                }
                "querySelector" | "querySelectorAll" | "closest" | "matches" | "$" | "jQuery"
                    if !text.trim_start().starts_with('<') =>
                {
                    let mut w = Styles {
                        out: self,
                        source,
                        path: &f.path,
                        text,
                        module: None,
                        own: false,
                        modules,
                    };
                    w.selector(&lex(text).tokens, t.span.start, false);
                }
                _ => {}
            }
            self.dashed(src, t.span, source);
            self.rough.push(Rough {
                source,
                span: t.span,
                before: t.before,
                after: t.after,
                what: "a string",
            });
        }
        let (members, open) = values.members_and_open(index, ENDING);
        for m in members {
            let Some(there) = module(modules, &f.path, &m.module) else {
                continue;
            };
            self.entries.push(Entry {
                space: Space::Class,
                name: m.name,
                module: Some(there),
                own: false,
                place: at(source, m.span, Form::Member),
            });
        }
        for o in open {
            let there = module(modules, &f.path, &o.module);
            self.open.extend(there.map(|m| (source, o.span, m)));
        }
    }

    /// Classes that are certain, such as those for `classList.add`.
    fn words(&mut self, text: &str, from: usize, source: usize) {
        for (word, span) in words(text, from) {
            let place = Place {
                source,
                span,
                definition: false,
                doubt: None,
                form: Form::Plain,
            };
            self.add(Space::Class, word, place);
        }
    }

    /// `var(--x)` in a string, as in `bg-[var(--x)]`.
    fn dashed(&mut self, src: &str, within: Span, source: usize) {
        let text = within.of(src);
        for (i, _) in text.match_indices("var(") {
            let rest = &text[i + 4..];
            let start = i + 4 + rest.len() - rest.trim_start().len();
            let name = &text[start..];
            let name = &name[..name.find(|c| !name_char(c)).unwrap_or(name.len())];
            if name.starts_with("--") && name.len() > 2 {
                let at = within.start + start;
                let place = Place {
                    source,
                    span: Span::new(at, at + name.len()),
                    definition: false,
                    doubt: None,
                    form: Form::Plain,
                };
                self.add(Space::Property, name, place);
            }
        }
    }

    /// `--gap: {n}px; --{name}: 1`, which is not read as styles.
    fn style(&mut self, text: &str, from: usize, source: usize) {
        for (i, _) in text.match_indices("--") {
            let begins = text[..i].trim_end();
            if !(begins.is_empty() || begins.ends_with([';', '}', '>'])) {
                continue;
            }
            let rest = &text[i..];
            let end = rest.find(|c| !name_char(c)).unwrap_or(rest.len());
            let span = Span::new(from + i, from + i + end);
            let after = rest[end..].trim_start();
            if after.starts_with(':') && end > 2 {
                let mut place = Place::plain(source, span);
                place.definition = true;
                self.add(Space::Property, &rest[..end], place);
            } else if after.starts_with(['{', '<', '$']) {
                self.rough.push(Rough {
                    source,
                    span,
                    before: false,
                    after: true,
                    what: "an attribute",
                });
            }
        }
    }

    fn attribute(&mut self, src: &str, name: &str, span: Span, source: usize) {
        /// Those that say something to people, or about something else.
        const OTHERS: [&str; 24] = [
            "type",
            "name",
            "src",
            "srcset",
            "alt",
            "title",
            "placeholder",
            "value",
            "content",
            "role",
            "rel",
            "target",
            "lang",
            "charset",
            "action",
            "method",
            "aria-label",
            "width",
            "height",
            "viewBox",
            "d",
            "fill",
            "stroke",
            "style",
        ];
        const IDS: [&str; 15] = [
            "id",
            "for",
            "htmlFor",
            "list",
            "form",
            "headers",
            "aria-labelledby",
            "aria-describedby",
            "aria-controls",
            "aria-owns",
            "aria-activedescendant",
            "aria-details",
            "aria-errormessage",
            "popovertarget",
            "commandfor",
        ];
        let text = span.of(src);
        let place = |span: Span| Place {
            source,
            span,
            definition: false,
            doubt: None,
            form: Form::Plain,
        };
        self.dashed(src, span, source);
        let filled = text.contains(['{', '<', '$']);
        if IDS.contains(&name) {
            for (word, span) in words(text, span.start) {
                if !word.contains(['{', '<', '$', '}', '>', '%']) {
                    self.add(Space::Id, word, place(span));
                }
            }
        } else if name.ends_with("href") {
            if let Some(id) = text.strip_prefix('#').filter(|t| !t.is_empty() && !filled) {
                self.add(Space::Id, id, place(Span::new(span.start + 1, span.end)));
            }
            return;
        } else if OTHERS.contains(&name) {
            if name == "style" && filled {
                self.style(text, span.start, source);
            }
            return;
        }
        // Between what a template or a framework fills in.
        let mut from = 0;
        let mut before = false;
        while from <= text.len() {
            let rest = &text[from..];
            let next = [
                ("{{", "}}"),
                ("{%", "%}"),
                ("<%", "%>"),
                ("<?", "?>"),
                ("{", "}"),
            ]
            .iter()
            .filter_map(|(open, close)| Some((rest.find(open)?, *close)))
            .min_by_key(|(at, _)| *at);
            let end = next.map_or(text.len(), |(at, _)| from + at);
            self.rough.push(Rough {
                source,
                span: Span::new(span.start + from, span.start + end),
                before,
                after: next.is_some(),
                what: "an attribute",
            });
            let Some((_, close)) = next else { break };
            let Some(p) = text[end..].find(close) else {
                break;
            };
            from = end + p + close.len();
            before = true;
        }
    }

    /// The source with this path.
    pub fn source(&self, path: &str) -> Option<usize> {
        self.sources.iter().position(|s| s.path == path)
    }

    /// What is named at this place, and where that name stands.
    pub fn at(&self, source: usize, offset: usize) -> Option<(Symbol, Span)> {
        let inside = |s: Span| s.start <= offset && offset <= s.end;
        let here = self.entries.iter();
        let here = here.filter(|e| e.place.source == source && inside(e.place.span));
        if let Some(e) = here.min_by_key(|e| e.place.span.end - e.place.span.start) {
            return Some((self.symbol(e), e.place.span));
        }
        // A string that may hold a class.
        let r = self.rough.iter();
        let r = r
            .filter(|r| r.source == source && inside(r.span))
            .min_by_key(|r| r.span.end - r.span.start)?;
        let text = r.span.of(&self.sources[source].text);
        let at = offset - r.span.start;
        if !text.is_char_boundary(at) {
            return None;
        }
        for part in [|c: char| !c.is_whitespace(), name_char] {
            let start = text[..at].rfind(|c| !part(c));
            let start = start.map_or(0, |i| {
                i + text[i..].chars().next().map_or(1, char::len_utf8)
            });
            let end = text[at..].find(|c| !part(c)).map_or(text.len(), |i| at + i);
            let word = &text[start..end];
            for space in [Space::Class, Space::Property, Space::Id, Space::Animation] {
                let known = self.by_name.get(&(space, word.to_string()));
                let known = known.into_iter().flatten().map(|i| &self.entries[*i]);
                if let Some(e) = known
                    .into_iter()
                    .find(|e| e.place.definition && e.module.is_none())
                {
                    let span = Span::new(r.span.start + start, r.span.start + end);
                    return Some((self.symbol(e), span));
                }
            }
        }
        None
    }

    fn symbol(&self, e: &Entry) -> Symbol {
        let mut name = e.name.clone();
        let mut home = e.module.map(Home::Module);
        if let (Some(m), Form::Member) = (e.module, e.place.form) {
            // `styles.aB` for `.a-b`
            let known = |n: &str| self.defined(e.space, n).any(|e| e.module == Some(m));
            for space in [Space::Class, Space::Id, Space::Animation] {
                if self.defined(space, &name).any(|e| e.module == Some(m)) {
                    return Symbol { space, name, home };
                }
            }
            if !known(&name) {
                let of = |e: &&Entry| {
                    e.module == Some(m) && e.place.definition && camel(&e.name) == name
                };
                if let Some(e) = self.entries.iter().find(of) {
                    name.clone_from(&e.name);
                }
            }
        }
        if home.is_none() && matches!(e.space, Space::Class | Space::Animation) {
            // Styles for one component, if there are no others.
            let all: Vec<&Entry> = self
                .defined(e.space, &name)
                .filter(|e| e.module.is_none())
                .collect();
            let here = all.iter().any(|d| d.place.source == e.place.source);
            if here && all.iter().all(|d| d.own) {
                home = Some(Home::Component(e.place.source));
            }
        }
        Symbol {
            space: e.space,
            name,
            home,
        }
    }

    fn known(&self, space: Space, name: &str) -> impl Iterator<Item = &Entry> {
        let list = self.by_name.get(&(space, name.to_string()));
        list.into_iter().flatten().map(|i| &self.entries[*i])
    }

    fn defined(&self, space: Space, name: &str) -> impl Iterator<Item = &Entry> {
        self.known(space, name).filter(|e| e.place.definition)
    }

    /// Everything of this name: `.btn`, `#top`, `--gap` or `@spin`.
    pub fn named(&self, written: &str) -> Result<Vec<Symbol>, String> {
        let (space, name) = match written.chars().next() {
            Some('.') => (Space::Class, &written[1..]),
            Some('#') => (Space::Id, &written[1..]),
            Some('@') => (Space::Animation, &written[1..]),
            Some('-') if written.starts_with("--") => (Space::Property, written),
            _ => {
                return Err(format!(
                    "`{written}`: write `.name` for a class, `#name` for an ID, `--name` for a \
                     custom property, or `@name` for an animation"
                ));
            }
        };
        let mut out: Vec<Symbol> = Vec::new();
        for e in self.defined(space, name) {
            let s = self.symbol(e);
            if !out.contains(&s) {
                out.push(s);
            }
        }
        if out.is_empty() {
            self.no_recipe(space, name)?;
        }
        // First the one that is everybody's.
        out.sort_by_key(|s| s.home.is_some());
        Ok(out)
    }

    fn no_recipe(&self, space: Space, name: &str) -> Result<(), String> {
        let made = |recipe: &str| {
            let rest = name.strip_prefix(recipe);
            rest.is_some_and(|r| r.is_empty() || r.starts_with("__"))
        };
        let found = self.recipes.iter().find(|r| made(&r.0));
        match found.filter(|_| space == Space::Class) {
            None => Ok(()),
            Some((_, source, span)) => Err(format!(
                "`.{name}` comes from the recipe at {}, which cannot be renamed yet",
                self.shown(*source, *span)
            )),
        }
    }

    /// The file that a name is of, if it is not everybody's.
    pub fn home(&self, s: &Symbol) -> Option<&str> {
        let (Home::Module(i) | Home::Component(i)) = s.home?;
        Some(&self.sources[i].path)
    }

    /// What a name in the styles of a file stands for, also if it is not there
    /// any more.
    pub(crate) fn symbol_in(&self, source: Option<usize>, space: Space, name: &str) -> Symbol {
        let here = |e: &&Entry| Some(e.place.source) == source;
        if let Some(e) = self.defined(space, name).find(here) {
            return self.symbol(e);
        }
        let module =
            |i: &usize| self.sources[*i].path.ends_with(ENDING) && space != Space::Property;
        Symbol {
            space,
            name: name.into(),
            home: source.filter(module).map(Home::Module),
        }
    }

    /// What was not read, and how many files.
    pub(crate) fn skipped(&self) -> impl Iterator<Item = (&String, &usize)> {
        self.skipped.iter()
    }

    /// Definitions first, then uses, then what only may be one.
    pub fn places(&self, s: &Symbol) -> Vec<Place> {
        self.all_places(s, true)
    }

    /// Without looking for words that may be the name.
    pub(crate) fn certain(&self, s: &Symbol) -> Vec<Place> {
        self.all_places(s, false)
    }

    fn all_places(&self, s: &Symbol, search: bool) -> Vec<Place> {
        let module = match s.home {
            Some(Home::Module(m)) => Some(m),
            _ => None,
        };
        let mut out: Vec<Place> = Vec::new();
        let own: HashSet<usize> = self
            .defined(s.space, &s.name)
            .filter(|e| e.own)
            .map(|e| e.place.source)
            .collect();
        // Scripts do not say whether `styles.a` is a class.
        let spaces = [Some(s.space), module.map(|_| Space::Class)];
        let spaces = spaces.iter().flatten().enumerate();
        for (i, space) in spaces {
            if i > 0 && s.space == Space::Class {
                break;
            }
            for e in self.known(*space, &s.name) {
                if e.module != module || i > 0 && e.place.form != Form::Member {
                    continue;
                }
                let mut p = e.place.clone();
                if let Some(Home::Component(c)) = s.home
                    && c != p.source
                {
                    if own.contains(&p.source) {
                        continue;
                    }
                    p.doubt = Some(format!(
                        "it is in another file than the styles of `{}`",
                        self.sources[c].path
                    ));
                }
                out.push(p);
            }
        }
        if let Some(m) = module {
            let short = camel(&s.name);
            for e in self.known(Space::Class, &short).filter(|_| short != s.name) {
                if e.module == Some(m) && e.place.form == Form::Member {
                    let mut p = e.place.clone();
                    p.form = Form::Camel;
                    p.doubt = Some(format!("a tool has to make it of `{}`", s.name));
                    out.push(p);
                }
            }
            for (source, span, _) in self.open.iter().filter(|o| o.2 == m) {
                out.push(Place {
                    source: *source,
                    span: *span,
                    definition: false,
                    doubt: Some("it may take any name of the file".into()),
                    form: Form::Fixed,
                });
            }
        } else if search {
            self.search(s, &mut out);
        }
        let mut seen = HashSet::new();
        out.retain(|p| seen.insert((p.source, p.span.start)));
        out.sort_by_key(|p| (p.doubt.is_some(), !p.definition, p.source, p.span.start));
        out
    }

    /// Whatever else may mean it.
    fn search(&self, s: &Symbol, out: &mut Vec<Place>) {
        let name = s.name.as_str();
        let other = match s.home {
            Some(Home::Component(c)) => Some(c),
            _ => None,
        };
        let mut push = |source: usize, span: Span, doubt: String, form: Form| {
            if other.is_none_or(|c| c == source) {
                out.push(Place {
                    source,
                    span,
                    definition: false,
                    doubt: Some(doubt),
                    form,
                });
            }
        };
        for r in &self.rough {
            let text = r.span.of(&self.sources[r.source].text);
            for (i, _) in text.match_indices(name) {
                let (a, z) = (&text[..i], &text[i + name.len()..]);
                let clear = |c: Option<char>| !c.is_some_and(name_char);
                let last = a.chars().next_back();
                let edges = clear(last)
                    && clear(z.chars().next())
                    && !(i == 0 && r.before)
                    && !(z.is_empty() && r.after);
                let fits = match s.space {
                    // `#top`, or nothing else at all. `a/b.c` is a file.
                    Space::Id => last == Some('#') || a.is_empty() && z.is_empty(),
                    Space::Property => true,
                    _ => !matches!(last, Some('/' | '@' | '#')) && !z.starts_with('/'),
                };
                if edges && fits {
                    let span = Span::new(r.span.start + i, r.span.start + i + name.len());
                    push(
                        r.source,
                        span,
                        format!("{} has this word", r.what),
                        Form::Plain,
                    );
                }
            }
            // `btn-${size}`
            let part = |w: &str| {
                w.chars().count() > 2 && w.len() < name.len()
                    || w.len() > 1 && w.ends_with(['-', '_'])
            };
            let edge = |c: char| !name_char(c);
            if r.after {
                let start = text.rfind(edge).map_or(0, |i| {
                    i + text[i..].chars().next().map_or(1, char::len_utf8)
                });
                let word = &text[start..];
                if part(word) && name.starts_with(word) && !(start == 0 && r.before) {
                    let span = Span::new(r.span.start + start, r.span.end);
                    let why = "a name is put together here that can be this one";
                    push(r.source, span, why.into(), Form::Fixed);
                }
            }
            if r.before {
                let word = &text[..text.find(edge).unwrap_or(text.len())];
                let part = word.chars().count() > 2 && word.len() < name.len();
                if part && name.ends_with(word) {
                    let span = Span::new(r.span.start, r.span.start + word.len());
                    let why = "a name is put together here that can be this one";
                    push(r.source, span, why.into(), Form::Fixed);
                }
            }
        }
        let keys = self.keys.get(name).filter(|_| s.space == Space::Class);
        for (source, span, form) in keys.into_iter().flatten() {
            let why = "a property has this name, and may become a class";
            push(*source, *span, why.into(), *form);
        }
        for (source, span) in &self.begins {
            let begin = span.of(&self.sources[*source].text);
            let rest = name.strip_prefix(begin).filter(|_| !begin.is_empty());
            if s.space == Space::Class && rest.is_some_and(|r| r.starts_with('-')) {
                let why = "classes are made of this name, and this can be one";
                push(*source, *span, why.into(), Form::Fixed);
            }
        }
        for p in self
            .patterns
            .iter()
            .filter(|p| p.space == s.space && !p.value.is_empty())
        {
            let v = p.value.as_str();
            let hit = match p.how {
                '=' | '~' => {
                    let mut words = v.split_ascii_whitespace();
                    words.any(|w| w == name)
                }
                '^' | '|' => name.starts_with(v),
                '$' => name.ends_with(v),
                _ => name.contains(v),
            };
            if hit {
                let why = "the selector looks at the text of the attribute";
                push(p.source, p.span, why.into(), Form::Fixed);
            }
        }
    }

    /// What stands around a definition.
    pub fn rule(&self, p: &Place) -> Option<Rule> {
        let file = &self.sources[p.source];
        let part = match file.path.ends_with(".css") {
            true => file.text.clone(),
            false => {
                let e = embedded(&file.text);
                let sheet = e.sheets.iter().find(|s| within(p.span, **s));
                match sheet {
                    Some(s) => only(&file.text, &[*s], ""),
                    None => {
                        let inline = e.inline.iter().find(|s| within(p.span, **s))?;
                        let text = format!("style=\"{}\"", inline.of(&file.text));
                        return Some(Rule {
                            span: *inline,
                            text,
                        });
                    }
                }
            }
        };
        let sheet = parse(&part);
        let mut around: Vec<&Item> = Vec::new();
        let mut items = &sheet.items;
        while let Some(i) = items.iter().find(|i| within(p.span, i.span())) {
            around.push(i);
            items = match i {
                Item::Style(r) => &r.items,
                Item::At(r) => &r.items,
                _ => break,
            };
        }
        let mut out = String::new();
        let last = around
            .iter()
            .rposition(|i| !matches!(i, Item::Declaration(_)))?;
        for (depth, item) in around[..=last].iter().enumerate() {
            let (head, items) = match item {
                Item::Style(r) => (r.prelude.of(&part).trim().to_string(), &r.items),
                Item::At(r) => (
                    format!("@{} {}", r.name, r.prelude.of(&part).trim()),
                    &r.items,
                ),
                _ => return None,
            };
            let indent = "  ".repeat(depth);
            out += &format!("{indent}{} {{\n", short(&head));
            if depth < last {
                continue;
            }
            // Of a long list, what this is about.
            let of = around.get(last + 1).map(|i| i.span());
            let list: Vec<&Item> = items
                .iter()
                .filter(|i| of.is_none_or(|s| i.span() == s))
                .collect();
            for i in list.iter().take(LINES) {
                let text = match i {
                    Item::Declaration(_) => {
                        i.span().of(&part).trim_end_matches(';').to_string() + ";"
                    }
                    Item::Style(r) => format!("{} {{ … }}", r.prelude.of(&part).trim()),
                    Item::At(r) => format!("@{} {} {{ … }}", r.name, r.prelude.of(&part).trim()),
                    Item::Invalid(_) => continue,
                };
                out += &format!("{indent}  {}\n", short(&text));
            }
            if list.len() > LINES {
                out += &format!("{indent}  …\n");
            }
        }
        for depth in (0..=last).rev() {
            out += &"  ".repeat(depth);
            out += "}\n";
        }
        Some(Rule {
            span: around[last].span(),
            text: out.trim_end().to_string(),
        })
    }

    /// Gives it another name. The error says why that cannot be.
    pub fn rename(&self, s: &Symbol, new: &str) -> Result<Renamed, String> {
        let mut out = Renamed::default();
        let shown = written(s.space, &s.name);
        let new = match s.space {
            Space::Class => new.strip_prefix('.').unwrap_or(new),
            Space::Id => new.strip_prefix('#').unwrap_or(new),
            _ => new.strip_prefix('@').unwrap_or(new),
        };
        fits(s.space, new)?;
        if new == s.name {
            return Ok(out);
        }
        let module = match s.home {
            Some(Home::Module(m)) => Some(m),
            _ => None,
        };
        let locate = |p: &Place| self.shown(p.source, p.span);
        self.no_recipe(s.space, &s.name)?;
        if self.defined(s.space, &s.name).all(|e| e.module != module) {
            return Err(format!(
                "no stylesheet that was read has `{shown}`; it may come from a package, or from \
                 a file in another language"
            ));
        }
        let taken = self.known(s.space, new).find(|e| e.module == module);
        if let Some(e) = taken {
            return Err(format!(
                "`{}` exists already, at {}; the two would become one",
                written(s.space, new),
                locate(&e.place)
            ));
        }
        let mut origins = Origins::new(&self.sources);
        for p in self.places(s) {
            if let Some(from) = origins.of(p.source, p.span.start) {
                let line = format!("made from {}:{}; change it there", from.file, from.line);
                out.left.push((p.source, p.span, line));
                continue;
            }
            let file = &self.sources[p.source];
            if generated(&file.path, &file.text) {
                let why = "a tool wrote this file; change what it is made from";
                out.left.push((p.source, p.span, why.into()));
                continue;
            }
            match self.write(&p, new) {
                Some((span, text)) => out.edits.push(Edit {
                    source: p.source,
                    span,
                    text,
                    doubt: p.doubt,
                }),
                None => {
                    let why = p
                        .doubt
                        .unwrap_or_else(|| format!("`{new}` cannot be written here"));
                    out.left.push((p.source, p.span, why));
                }
            }
        }
        if s.space == Space::Property && self.themed.contains(&s.name) {
            out.notes.push(format!(
                "`{shown}` is in `@theme`: classes that Tailwind makes of it are not renamed"
            ));
        }
        if s.space == Space::Id {
            out.notes.push(format!(
                "links to `#{}` from elsewhere are not known",
                s.name
            ));
        }
        for (why, n) in self.skipped.iter().filter(|(why, _)| why.starts_with("`.")) {
            let kind = why.split('`').nth(1).unwrap_or("");
            out.notes
                .push(format!("{n} `{kind}` file(s) were not read"));
        }
        Ok(out)
    }

    fn shown(&self, source: usize, span: Span) -> String {
        let s = &self.sources[source];
        let (line, column) = locate(&s.text, span.start);
        format!("{}:{line}:{column}", s.path)
    }

    /// The new name as it has to be written in this place.
    fn write(&self, p: &Place, new: &str) -> Option<(Span, String)> {
        let src = self.sources[p.source].text.as_str();
        let old = p.span.of(src);
        let mut chars = new.chars();
        let word = chars
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
            && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$');
        let after = src[p.span.end..].trim_start().chars().next();
        let text = match p.form {
            Form::Fixed => return None,
            Form::Css => escape(new),
            Form::Plain => new.to_string(),
            Form::Toggle => {
                if new.contains(['/', '>']) {
                    return None;
                }
                match src[p.span.end..].starts_with('=') {
                    true => new.to_string(),
                    false => format!("{new}={{{old}}}"),
                }
            }
            Form::Key => {
                let key = if word {
                    new.to_string()
                } else {
                    format!("\"{new}\"")
                };
                match after {
                    Some(':') => key,
                    Some(',' | '}') => format!("{key}: {old}"),
                    _ => return None,
                }
            }
            Form::Member | Form::Camel => {
                let short = camel(new);
                let new = if p.form == Form::Camel { &short } else { new };
                let before = &src[..p.span.start];
                if before.ends_with(['"', '\'']) || word || p.form == Form::Camel {
                    new.to_string()
                } else {
                    // Not `import { name }`.
                    let rest = before.strip_suffix('.')?;
                    let optional = rest.ends_with('?');
                    let start = p.span.start - 1 - usize::from(optional);
                    let dot = if optional { "?." } else { "" };
                    let span = Span::new(start, p.span.end);
                    return Some((span, format!("{dot}[\"{new}\"]")));
                }
            }
        };
        Some((p.span, text))
    }
}

/// One line of at most so many characters.
fn short(text: &str) -> String {
    const LENGTH: usize = 160;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(LENGTH) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line,
    }
}

/// As people write it.
pub fn written(space: Space, name: &str) -> String {
    match space {
        Space::Class => format!(".{name}"),
        Space::Id => format!("#{name}"),
        Space::Property => name.to_string(),
        Space::Animation => format!("@{name}"),
    }
}

impl Symbol {
    pub fn written(&self) -> String {
        written(self.space, &self.name)
    }
}

/// Can this be the name of such a thing, wherever it is written?
fn fits(space: Space, new: &str) -> Result<(), String> {
    let odd = |c: char| c.is_whitespace() || c.is_control() || "\"'`<>&{}\\$=".contains(c);
    let bad = match space {
        _ if new.is_empty() => true,
        Space::Class | Space::Id => new.contains(odd) || new.starts_with(['.', '#']),
        Space::Property => new.len() < 3 || !new.starts_with("--") || !new.chars().all(name_char),
        Space::Animation => {
            const WORDS: [&str; 6] = ["none", "initial", "inherit", "unset", "revert", "default"];
            !new.chars().all(name_char)
                || new.starts_with(|c: char| c.is_ascii_digit())
                || new.starts_with("--")
                || WORDS.iter().any(|w| w.eq_ignore_ascii_case(new))
                || new.eq_ignore_ascii_case("revert-layer")
                || TIMING.iter().any(|w| w.eq_ignore_ascii_case(new))
        }
    };
    match (bad, space) {
        (false, _) => Ok(()),
        (true, Space::Property) => Err(format!("`{new}`: a custom property is called `--name`")),
        (true, _) => Err(format!("`{new}` cannot be a name everywhere it is needed")),
    }
}

/// Words in `animation` that are not names, or not certainly.
const TIMING: [&str; 21] = [
    "ease",
    "ease-in",
    "ease-out",
    "ease-in-out",
    "linear",
    "step-start",
    "step-end",
    "infinite",
    "normal",
    "reverse",
    "alternate",
    "alternate-reverse",
    "forwards",
    "backwards",
    "both",
    "running",
    "paused",
    "auto",
    "replace",
    "add",
    "accumulate",
];

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii()
}

fn within(a: Span, b: Span) -> bool {
    b.start <= a.start && a.end <= b.end
}

/// Words between spaces.
fn words(text: &str, from: usize) -> impl Iterator<Item = (&str, Span)> {
    text.split_ascii_whitespace().map(move |w| {
        let at = from + (w.as_ptr() as usize - text.as_ptr() as usize);
        (w, Span::new(at, at + w.len()))
    })
}

/// As `Modules::find`.
fn module(modules: &HashMap<&str, usize>, from: &str, address: &str) -> Option<usize> {
    if address.starts_with('.') {
        let path = files::display(&clean(&Path::new(from).parent()?.join(address)));
        return modules.get(path.as_str()).copied();
    }
    let (_, rest) = address.split_once('/')?;
    let end = format!("/{rest}");
    let mut found = modules
        .iter()
        .filter(|(p, _)| p.ends_with(&end) || **p == rest);
    let one = *found.next()?.1;
    found.next().is_none().then_some(one)
}

/// Reads one stylesheet.
struct Styles<'a, 'b> {
    out: &'a mut Index,
    source: usize,
    path: &'b str,
    text: &'b str,
    module: Option<usize>,
    own: bool,
    modules: &'b HashMap<&'b str, usize>,
}

impl Styles<'_, '_> {
    fn sheet(&mut self, sheet: &Sheet) {
        self.items(sheet, &sheet.items, false);
    }

    fn push(
        &mut self,
        space: Space,
        name: &str,
        span: Span,
        definition: bool,
        module: Option<usize>,
        own: bool,
    ) {
        self.out.entries.push(Entry {
            space,
            name: name.into(),
            module,
            own,
            place: Place {
                source: self.source,
                span,
                definition,
                doubt: None,
                form: Form::Css,
            },
        });
    }

    fn items(&mut self, sheet: &Sheet, items: &[Item], theme: bool) {
        for item in items {
            match item {
                Item::Style(r) => {
                    self.selector(&sheet.tokens[r.prelude_tokens.clone()], 0, true);
                    self.items(sheet, &r.items, false);
                }
                Item::At(r) => {
                    let prelude = &sheet.tokens[r.prelude_tokens.clone()];
                    self.properties(prelude);
                    match r.name.as_str() {
                        "function" => {
                            let own = |t: &&Token| matches!(t.kind, Kind::Ident(_));
                            for (name, span) in prelude.iter().filter(own).filter_map(word) {
                                if name.starts_with("--") {
                                    self.push(Space::Property, name, span, true, None, false);
                                }
                            }
                        }
                        "scope" => self.selector(prelude, 0, true),
                        "keyframes" | "-webkit-keyframes" | "-moz-keyframes" => {
                            if let Some((name, span)) = prelude.iter().find_map(word) {
                                let (m, own) = (self.module, self.own);
                                self.push(Space::Animation, name, span, true, m, own);
                            }
                        }
                        "property" => {
                            if let Some((name, span)) = prelude.iter().find_map(word) {
                                self.push(Space::Property, name, span, true, None, false);
                            }
                        }
                        "apply" => self.apply(r.prelude),
                        "utility" => {
                            if let Some((name, span)) = prelude.iter().find_map(word) {
                                self.push(Space::Class, name, span, true, None, false);
                            }
                        }
                        "recipe" => {
                            if let Some((name, span)) = prelude.iter().find_map(word) {
                                let recipe = (name.to_string(), self.source, span);
                                self.out.recipes.push(recipe);
                            }
                        }
                        _ => {}
                    }
                    self.items(sheet, &r.items, r.name == "theme" || theme);
                }
                Item::Declaration(d) => self.declaration(sheet, d, theme),
                Item::Invalid(i) => self.out.rough.push(Rough {
                    source: self.source,
                    span: i.span,
                    before: false,
                    after: false,
                    what: "a rule that browsers drop",
                }),
            }
        }
    }

    fn declaration(&mut self, sheet: &Sheet, d: &Declaration, theme: bool) {
        let value = &sheet.tokens[d.value_tokens.clone()];
        self.properties(value);
        if d.name.starts_with("--") {
            self.push(Space::Property, &d.name, d.name_span, true, None, false);
            if theme {
                self.out.themed.insert(d.name.clone());
            }
            // It may be a name for `animation`, or for `var` elsewhere.
            self.out.rough.push(Rough {
                source: self.source,
                span: d.value,
                before: false,
                after: false,
                what: "the value of a custom property",
            });
            return;
        }
        let name = d
            .name
            .trim_start_matches("-webkit-")
            .trim_start_matches("-moz-");
        match name {
            "animation" | "animation-name" => {
                for (n, span) in value.iter().filter_map(word) {
                    if !TIMING.contains(&n.to_ascii_lowercase().as_str()) {
                        let (m, own) = (self.module, self.own);
                        self.push(Space::Animation, n, span, false, m, own);
                    }
                }
            }
            "transition" | "transition-property" | "will-change" => {
                for (n, span) in value.iter().filter_map(word) {
                    if n.starts_with("--") {
                        self.push(Space::Property, n, span, false, None, false);
                    }
                }
            }
            "composes" => self.composes(value),
            _ => {}
        }
    }

    /// `composes: a b from "./c.module.css", d`
    fn composes(&mut self, value: &[Token]) {
        for part in value.split(|t| t.kind == Kind::Comma) {
            let names: Vec<(&str, Span)> = part.iter().filter_map(word).collect();
            let (names, there) = match &names[..] {
                [names @ .., (from, _), (file, _)] if *from == "from" => {
                    let there = match *file {
                        "global" => None,
                        f => match module(self.modules, self.path, f) {
                            Some(m) => Some(m),
                            None => continue,
                        },
                    };
                    (names, there)
                }
                names => (names, self.module),
            };
            for (name, span) in names {
                self.push(Space::Class, name, *span, false, there, false);
            }
        }
    }

    /// `@apply hover:btn !card;`
    fn apply(&mut self, prelude: Span) {
        for (w, span) in words(prelude.of(self.text), prelude.start) {
            let name = w.trim_matches('!');
            let start = span.start + (name.as_ptr() as usize - w.as_ptr() as usize);
            let cut = match name.contains('[') {
                true => 0,
                false => name.rfind(':').map_or(0, |i| i + 1),
            };
            let name = &name[cut..];
            if name.is_empty() || w == "!important" {
                continue;
            }
            let span = Span::new(start + cut, start + cut + name.len());
            self.push(Space::Class, name, span, false, None, false);
            if let Some(e) = self.out.entries.last_mut() {
                e.place.form = Form::Plain;
            }
        }
    }

    /// `var(--x)`, and what Tailwind and `@container style()` have.
    fn properties(&mut self, tokens: &[Token]) {
        const TAKE: [&str; 5] = ["var", "theme", "--theme", "style", "--alpha"];
        for (i, t) in tokens.iter().enumerate() {
            let Kind::Function(f) = &t.kind else { continue };
            if !TAKE.contains(&f.to_ascii_lowercase().as_str()) {
                continue;
            }
            if f.eq_ignore_ascii_case("style") {
                self.compared(&tokens[i + 1..]);
                continue;
            }
            let space = |t: &&Token| !matches!(t.kind, Kind::Whitespace | Kind::Comment);
            if let Some((name, span)) = tokens[i + 1..].iter().find(space).and_then(word)
                && name.starts_with("--")
            {
                self.push(Space::Property, name, span, false, None, false);
            }
        }
    }

    /// `style(--a: b)`, and `style(1px <= --a)`, which compares any of them.
    fn compared(&mut self, tokens: &[Token]) {
        let mut open = 1;
        let mut value = false;
        for t in tokens {
            match &t.kind {
                Kind::Function(_) | Kind::Open(_) => open += 1,
                Kind::Close(_) => open -= 1,
                Kind::Colon => value = true,
                _ => {}
            }
            if open == 0 {
                break;
            }
            // `style((--a: b) and (--c: d))`
            if matches!(t.kind, Kind::Open(_) | Kind::Close(_)) {
                value = false;
            }
            if let Some((name, span)) = word(t)
                && name.starts_with("--")
                && matches!(t.kind, Kind::Ident(_))
                && !value
            {
                self.push(Space::Property, name, span, false, None, false);
            }
        }
    }

    /// The names in a selector. `shift` is where the text of the tokens is.
    fn selector(&mut self, tokens: &[Token], shift: usize, definition: bool) {
        // As in `modules`: `:global(…)`, and `:global` before the rest.
        let mut inside: Vec<bool> = Vec::new();
        let mut behind = false;
        for (i, t) in tokens.iter().enumerate() {
            let before = |n: usize| i.checked_sub(n).map(|i| &tokens[i].kind);
            let colon = before(1) == Some(&Kind::Colon) && before(2) != Some(&Kind::Colon);
            let global = inside.last().copied().unwrap_or(behind);
            let (module, own) = match global {
                true => (None, false),
                false => (self.module, self.own),
            };
            let at = |span: Span| Span::new(span.start + shift, span.end + shift);
            match &t.kind {
                Kind::Function(f) => inside.push(match f.as_str() {
                    "global" if colon => true,
                    "local" if colon => false,
                    _ => global,
                }),
                Kind::Open('[') => {
                    inside.push(global);
                    self.attribute(&tokens[i + 1..], shift);
                }
                Kind::Open(_) => inside.push(global),
                Kind::Close(_) => {
                    inside.pop();
                }
                Kind::Comma if inside.is_empty() => behind = false,
                Kind::Ident(n) if colon && n == "global" => behind = true,
                Kind::Ident(n) if colon && n == "local" => behind = false,
                Kind::Ident(n) if before(1) == Some(&Kind::Delim('.')) => {
                    self.push(Space::Class, n, at(t.span), definition, module, own);
                }
                Kind::Hash(n, true) => {
                    let span = Span::new(t.span.start + 1, t.span.end);
                    self.push(Space::Id, n, at(span), definition, module, false);
                }
                _ => {}
            }
        }
    }

    /// Behind the bracket of `[class^="btn-"]`.
    fn attribute(&mut self, tokens: &[Token], shift: usize) {
        let end = tokens.iter().position(|t| matches!(t.kind, Kind::Close(_)));
        let mut inside = tokens[..end.unwrap_or(0)]
            .iter()
            .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment));
        let space = match inside.next().and_then(word) {
            Some((n, _)) if n.eq_ignore_ascii_case("class") => Space::Class,
            Some((n, _)) if n.eq_ignore_ascii_case("id") => Space::Id,
            _ => return,
        };
        let Some(how) = inside.next().map(|t| t.span.of(self.text)) else {
            return;
        };
        let Some(t) = inside.next() else { return };
        let Some((value, mut span)) = word(t) else {
            return;
        };
        let quoted = matches!(t.kind, Kind::String(_));
        if quoted {
            span = Span::new(span.start + 1, span.end.max(span.start + 2) - 1);
        }
        let plain = !quoted || span.of(self.text) == value;
        let single = !value.is_empty() && !value.contains(char::is_whitespace);
        let span = Span::new(span.start + shift, span.end + shift);
        if matches!(how, "=" | "~=") && plain && single {
            self.push(space, value, span, false, None, false);
            if let Some(e) = self.out.entries.last_mut().filter(|_| quoted) {
                e.place.form = Form::Plain;
            }
            return;
        }
        self.out.patterns.push(Pattern {
            source: self.source,
            span,
            space,
            how: how.chars().next().unwrap_or('='),
            value: value.into(),
        });
    }
}

fn word(t: &Token) -> Option<(&str, Span)> {
    match &t.kind {
        Kind::Ident(n) | Kind::String(n) => Some((n, t.span)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(files: &[(&str, &str)]) -> Index {
        let all = files.iter().map(|(path, text)| Source {
            path: (*path).into(),
            text: (*text).into(),
        });
        let (css, markup) = all.partition(|s| s.path.ends_with(".css"));
        let found = Found {
            css,
            markup,
            ..Found::default()
        };
        Index::new(found, &|_| None)
    }

    /// The changed files, with what is not certain, and how much is left.
    fn renamed(files: &[(&str, &str)], old: &str, new: &str) -> Result<(String, usize), String> {
        let index = index(files);
        let all = index.named(old)?;
        let r = index.rename(all.first().ok_or("nothing")?, new)?;
        let new = r.changes(&index).into_iter().map(|c| c.new);
        Ok((new.collect::<Vec<_>>().join("\n"), r.left.len()))
    }

    #[test]
    fn each_way_to_write_a_name() {
        let css = ("a.css", ".a{}");
        for (path, old, new) in [
            (
                "x.css",
                "@media x{.b .a:not(.a){}}",
                "@media x{.b .n-1:not(.n-1){}}",
            ),
            (
                "x.css",
                ".b{@apply hover:a !a a/2;}",
                ".b{@apply hover:n-1 !n-1 a/2;}",
            ),
            (
                "x.css",
                "@scope (.a) to (.\\61 ){}",
                "@scope (.n-1) to (.n-1){}",
            ),
            ("x.css", "[class~='a']{}", "[class~='n-1']{}"),
            (
                "x.html",
                "<b class='a aa a-b x-a'>a</b>",
                "<b class='n-1 aa a-b x-a'>a</b>",
            ),
            (
                "x.html",
                "<style>.a{}</style><b class=a>",
                "<style>.n-1{}</style><b class=n-1>",
            ),
            (
                "x.jsx",
                "<b className={cx('a', {a})}/>",
                "<b className={cx('n-1', {\"n-1\": a})}/>",
            ),
            (
                "x.jsx",
                "<b className={cx({a: b})}/>",
                "<b className={cx({\"n-1\": b})}/>",
            ),
            ("x.jsx", "e.closest('.b > .a')", "e.closest('.b > .n-1')"),
            (
                "x.js",
                "e.classList?.add('b', 'a')",
                "e.classList?.add('b', 'n-1')",
            ),
            ("x.js", "e.addClass(\"a b\")", "e.addClass(\"n-1 b\")"),
            (
                "x.svelte",
                "<b class:a class:a={a}/>",
                "<b class:n-1={a} class:n-1={a}/>",
            ),
            (
                "x.vue",
                "<b :class=\"[{a}, 'a']\"/>",
                "<b :class=\"[{\"n-1\": a}, 'n-1']\"/>",
            ),
        ] {
            let r = renamed(&[css, (path, old)], ".a", "n-1").unwrap();
            assert_eq!(r, (format!(".n-1{{}}\n{new}"), 0), "{old}");
        }
    }

    #[test]
    fn other_kinds_of_names() {
        for (old, new, css, expected) in [
            (
                "--x",
                "--y",
                "@property --x{} .a{--x:1;--z:var( --x,var(--x-1));transition:--x 1s}",
                "@property --y{} .a{--y:1;--z:var( --y,var(--x-1));transition:--y 1s}",
            ),
            (
                "#a",
                "#1",
                "#a.a:not([id=a]){color:#aaa}",
                "#\\31 .a:not([id=\\31 ]){color:#aaa}",
            ),
            (
                "@a",
                "@b",
                "@keyframes a{} .a{animation:1s 'a', a linear;-webkit-animation-name:a}",
                "@keyframes b{} .a{animation:1s b, b linear;-webkit-animation-name:b}",
            ),
        ] {
            let r = renamed(&[("a.css", css)], old, new).unwrap();
            assert_eq!(r.0, expected);
        }
    }

    #[test]
    fn names_of_a_css_module() {
        let files = [
            ("a.css", ".a{}"),
            (
                "m.module.css",
                ".a{} :global(.a){} .b{composes:a} .c{composes:a from global}",
            ),
            ("n.module.css", ".a{composes:a from './m.module.css'}"),
            (
                "x.js",
                "import s, {a} from './m.module.css'; s.a; s?.a; s['a']; s[b];",
            ),
        ];
        let index = index(&files);
        let all = index.named(".a").unwrap();
        let homes: Vec<_> = all.iter().map(|s| index.home(s)).collect();
        assert_eq!(homes, [None, Some("m.module.css"), Some("n.module.css")]);
        let r = index.rename(&all[1], "a-b").unwrap();
        let new: Vec<_> = r.changes(&index).into_iter().map(|c| c.new).collect();
        assert_eq!(
            new,
            [
                ".a-b{} :global(.a){} .b{composes:a-b} .c{composes:a from global}",
                ".a{composes:a-b from './m.module.css'}",
                "import s, {a} from './m.module.css'; s[\"a-b\"]; s?.[\"a-b\"]; s['a-b']; s[b];",
            ]
        );
        assert_eq!(r.left.len(), 2, "the import, and what `b` is");
    }

    #[test]
    fn names_that_scripts_and_frameworks_put_together() {
        let css = ("a.css", ".a{} .go-enter-active{} :root{--x:1}");
        for (path, text, old, left) in [
            ("x.jsx", "const m = {a: b}; <i className={cx(m)}/>", ".a", 1),
            (
                "x.jsx",
                "const m = {}; m.a = b; <i className={cx(m)}/>",
                ".a",
                1,
            ),
            ("x.jsx", "const m = {a: b}; f(m.a)", ".a", 0),
            ("x.vue", "<Transition name='go'/>", ".go-enter-active", 1),
            (
                "x.vue",
                "<Transition :name=\"b ? 'go' : 'c'\"/>",
                ".go-enter-active",
                1,
            ),
            ("x.vue", "<i name='go'/>", ".go-enter-active", 0),
            (
                "x.jsx",
                "<CSSTransition classNames=\"go\"/>",
                ".go-enter-active",
                1,
            ),
        ] {
            let index = index(&[css, (path, text)]);
            let r = index.rename(&index.named(old).unwrap()[0], "n").unwrap();
            let possible = r.edits.iter().filter(|e| e.doubt.is_some()).count();
            assert_eq!(possible + r.left.len(), left, "{text}");
        }
    }

    #[test]
    fn custom_properties_outside_of_declarations() {
        for (path, old, new) in [
            (
                "x.css",
                "@function --f(--x <length>, --y: 1px){result: var(--x)}",
                "@function --f(--n <length>, --y: 1px){result: var(--n)}",
            ),
            (
                "x.css",
                "@container style(1px <= --x) and style((--x: --x) or (--x)){}",
                "@container style(1px <= --n) and style((--n: --x) or (--n)){}",
            ),
            (
                "x.svelte",
                "<i style:--x={a} style:--x|important={b}/><P --x='1'/>",
                "<i style:--n={a} style:--n|important={b}/><P --n='1'/>",
            ),
            (
                "x.svelte",
                "<i style=\"--x: {a}px; color: var(--x)\"/>",
                "<i style=\"--n: {a}px; color: var(--n)\"/>",
            ),
        ] {
            let r = renamed(&[("a.css", ".a{--x:1}"), (path, old)], "--x", "--n").unwrap();
            assert_eq!(r, (format!(".a{{--n:1}}\n{new}"), 0), "{old}");
        }
        let text = "<i style=\"--{a}: 1; --x{a}: 2\"/>";
        let files = [("a.css", ".a{--x1:1}"), ("x.svelte", text)];
        assert_eq!(renamed(&files, "--x1", "--n").unwrap().1, 2);
    }

    #[test]
    fn a_css_module_that_goes_elsewhere() {
        let css = ("m.module.css", ".a{}");
        for (text, new, left) in [
            ("const s = require('./m.module.css'); s.a", None, 1),
            ("const s = await import('./m.module.css'); s.a", None, 1),
            ("export { a } from './m.module.css'", None, 1),
            ("export { default as s } from './m.module.css'", None, 1),
            ("export * from './m.module.css'", None, 1),
            ("import './m.module.css'; s.a", None, 0),
            (
                "import * as n from './m.module.css'; n.default.a; n.a",
                Some("import * as n from './m.module.css'; n.default.b; n.b"),
                0,
            ),
            ("import * as n from './m.module.css'; f(n.default)", None, 1),
        ] {
            let r = renamed(&[css, ("x.js", text)], ".a", "b").unwrap();
            let all = new.map_or(".b{}".to_string(), |n| format!(".b{{}}\n{n}"));
            assert_eq!(r, (all, left), "{text}");
        }
    }

    #[test]
    fn styles_of_one_component() {
        let own = "<b class='a'/><style>.a{}</style>";
        let files = [
            ("x.svelte", own),
            ("y.svelte", own),
            ("z.svelte", "<b class='a'/>"),
        ];
        let index = index(&files);
        let all = index.named(".a").unwrap();
        assert_eq!(all.len(), 2);
        let r = index.rename(&all[0], "b").unwrap();
        let sure: Vec<_> = r.edits.iter().filter(|e| e.doubt.is_none()).collect();
        assert!(sure.len() == 2 && sure.iter().all(|e| e.source == 0));
        assert!(r.edits.iter().all(|e| e.source != 1), "it has its own");
    }

    #[test]
    fn what_is_not_certain() {
        let doubts = |text: &str| {
            let index = index(&[("a.css", ".btn-lg{}"), ("x.jsx", text)]);
            let places = index.places(&index.named(".btn-lg").unwrap()[0]);
            let of = |p: &Place| p.span.of(&index.sources[p.source].text).to_string();
            places.iter().skip(1).map(of).collect::<Vec<_>>().join("|")
        };
        for (text, expected) in [
            ("const a = {b: 'x btn-lg'}", "btn-lg"),
            ("f(`btn-${size}`)", "btn-"),
            ("f(kind + '-lg')", "-lg"),
            ("f('btn-' + size)", "btn-"),
            ("f('btn' + size)", "btn"),
            ("import './btn-lg'; f('./btn-lg.css', 'btn-lgx')", ""),
            ("<b data-target='.btn-lg' title='btn-lg'/>", "btn-lg"),
            // A comment, and text.
            ("/* btn-lg */ <b>btn-lg</b>", ""),
        ] {
            assert_eq!(doubts(text), expected, "{text}");
        }
    }

    #[test]
    fn names_that_cannot_be() {
        let files = [("a.css", ".a{--x:1;animation:s} .b{} @keyframes s{} #a{}")];
        for (old, new) in [
            (".a", "b"),
            (".a", "x y"),
            (".a", ""),
            (".a", "x\""),
            ("--x", "x"),
            ("--x", "--a b"),
            ("@s", "none"),
            ("@s", "linear"),
            (".c", "d"),
            ("a", "b"),
        ] {
            assert!(renamed(&files, old, new).is_err(), "{old} {new}");
        }
        let made = [("a.css", ".a{}\n/*# sourceMappingURL=a.css.map */")];
        assert_eq!(renamed(&made, ".a", "b").unwrap(), (String::new(), 1));
    }
}
