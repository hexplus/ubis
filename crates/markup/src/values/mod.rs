//! Which strings can an expression in a script give?
//!
//! Follows variables, functions, tables, properties of components and lists,
//! also into other files, as long as every string is written out somewhere.
//! This is not a parser for scripts. It gives up as soon as something is
//! unusual, above all when a name could mean more than what was found: whatever
//! is read here may leave out a variant, and whatever is not is kept.
//!
//! `lexer` has tokens, `code` finds the scripts in a file, `roles` says what a
//! name is where it stands, `links` which file imports what, and `flow` whether
//! anybody can change an object. `calls` finds everyone who calls a function.

mod calls;
pub mod classes;
mod code;
mod flow;
mod keys;
mod lexer;
mod links;
mod modules;
mod roles;
mod texts;

use crate::names::words;
use crate::scan::{Given, attributes};
use calls::*;
use code::*;
use flow::{Changes, Found, Node, name_key, under};
pub use keys::Property;
use lexer::*;
use links::*;
pub use modules::{Member, Open};
use roles::*;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
pub use texts::Text;
use ubis_analysis::Source;
use ubis_syntax::Span;

/// Everything that an expression can give.
#[derive(Clone, Default)]
pub struct Read {
    /// File, and the text between the quotes.
    pub strings: Vec<(usize, Span)>,
    /// Or `false`, `undefined`, or another word for nothing.
    pub nothing: bool,
    /// Names that were followed, by file.
    pub names: BTreeSet<(usize, String)>,
}

/// How the strings begin and end. Two that touch without a space would make a
/// word that is written nowhere.
#[derive(Clone, Copy, Debug)]
struct Shape {
    lead: bool,
    trail: bool,
    empty: bool,
}

const CLEAN: Shape = Shape {
    lead: true,
    trail: true,
    empty: true,
};
const WORD: Shape = Shape {
    lead: false,
    trail: false,
    empty: false,
};
/// Whatever it is, this is no better.
const WORST: Shape = Shape {
    lead: false,
    trail: false,
    empty: true,
};

impl Shape {
    fn or(self, o: Shape) -> Shape {
        Shape {
            lead: self.lead && o.lead,
            trail: self.trail && o.trail,
            empty: self.empty || o.empty,
        }
    }
}

/// A name in a file, with all that it stands for there.
#[derive(Default)]
struct Name {
    meanings: Vec<Meaning>,
    /// The names that other files see.
    exported: Vec<String>,
    /// Where it is used, as places in the tokens.
    used: Vec<usize>,
}

/// By file and name.
type By<T> = RefCell<HashMap<(usize, String), Option<Rc<T>>>>;

/// File, name, how far into its object, and whether lists are classes.
type Question = (usize, String, Vec<Key>, bool);

pub struct Values<'a> {
    files: &'a [Source],
    code: RefCell<HashMap<usize, Option<Rc<File>>>>,
    names: By<Name>,
    /// By file, name, and whether lists are classes.
    answers: RefCell<HashMap<(usize, String, bool), Option<Read>>>,
    /// What is written into the object of a name.
    changes: RefCell<HashMap<Node, Option<Rc<Changes>>>>,
    nodes: RefCell<HashMap<Node, Option<Rc<Found>>>>,
    refs: OnceCell<bool>,
    joins: RefCell<HashMap<(usize, String), bool>>,
    /// Filled by the check that is going on.
    found: RefCell<Found>,
    sites: By<Vec<Site>>,
    /// Their places by path, for imports, and by every end of the path.
    paths: HashMap<String, usize>,
    ends: OnceCell<HashMap<String, Vec<usize>>>,
    links: OnceCell<Links>,
    /// The names of the components of Vue.
    stems: OnceCell<Vec<(String, usize)>>,
    /// Files by the words in them.
    words: OnceCell<HashMap<&'a str, Vec<usize>>>,
}

/// One question.
struct Ask {
    out: Read,
    depth: usize,
    left: usize,
    /// Answers so far. `None` while it is being looked at.
    known: HashMap<Question, Option<Shape>>,
    /// Lists and objects are classes, as in `:class="[a, { b: on }]"`.
    lists: bool,
    /// Such a list was read.
    listed: bool,
}

/// All tokens of a file.
const EVERYWHERE: (usize, usize) = (0, usize::MAX);

/// Packages whose function joins classes: strings, lists, and names in objects.
const JOINERS: [&str; 3] = ["clsx", "clsx/lite", "classnames"];

/// Functions that give what they are given, or an object that acts like it.
const SAME: [&str; 14] = [
    "reactive",
    "structuredClone",
    "$state",
    "$derived",
    "$bindable",
    "readonly",
    "shallowReadonly",
    "unref",
    "toValue",
    "toRaw",
    "markRaw",
    "toRefs",
    "splitProps",
    "String",
];

/// Functions that make a component of a function.
const WRAPS: [&str; 3] = ["memo", "forwardRef", "observer"];

/// `const [value, set] = …`
const STATES: [&str; 3] = ["useState", "createSignal", "signal"];

/// `const value = …`, with the value in `value.value`.
const REFS: [&str; 5] = ["ref", "shallowRef", "signal", "useSignal", "customRef"];

impl<'a> Values<'a> {
    pub fn new(files: &'a [Source]) -> Self {
        let path = |(i, f): (usize, &Source)| (f.path.replace('\\', "/"), i);
        Values {
            files,
            code: RefCell::default(),
            names: RefCell::default(),
            answers: RefCell::default(),
            changes: RefCell::default(),
            nodes: RefCell::default(),
            refs: OnceCell::new(),
            joins: RefCell::default(),
            found: RefCell::default(),
            sites: RefCell::default(),
            paths: files.iter().enumerate().map(path).collect(),
            ends: OnceCell::new(),
            links: OnceCell::new(),
            stems: OnceCell::new(),
            words: OnceCell::new(),
        }
    }

    pub fn path(&self, file: usize) -> &str {
        &self.files[file].path
    }

    pub fn text_of(&self, file: usize, span: Span) -> &str {
        span.of(&self.files[file].text)
    }

    /// An expression that has to fill this span. `lists` as in [`Ask`].
    pub fn read(&self, file: usize, span: Span, lists: bool) -> Option<Read> {
        let tokens = self.filling(file, span)?;
        self.ask(file, &tokens, lists)
    }

    /// The tokens of an expression, if nothing else is in the span.
    fn filling(&self, file: usize, span: Span) -> Option<Vec<Token>> {
        let src = &self.files[file].text[..span.end];
        let tokens = expression(src, span.start)?;
        // Nothing may be left, such as a comma.
        let mut rest = Lexer::new(src, tokens.last()?.end);
        rest.next().is_none().then_some(tokens)
    }

    /// Text with expressions in braces, as in Svelte's `class="a {b}"`.
    pub fn read_mixed(&self, file: usize, span: Span) -> Option<Read> {
        let mut ask = Ask::new(false);
        self.mixed(&mut ask, file, span)?;
        Some(ask.out)
    }

    /// The classes among the attributes that this object stands for.
    pub fn read_attributes(&self, file: usize, span: Span) -> Option<Read> {
        let tokens = self.filling(file, span)?;
        let word = match &tokens[..] {
            [one] if one.kind == Kind::Word => self.text(file, one),
            _ => "",
        };
        // Not a name that anything can have.
        let key = (file, format!("...{word}"), true);
        if !word.is_empty()
            && let Some(known) = self.answers.borrow().get(&key)
        {
            return known.clone();
        }
        let read = self.attributes_of(file, &tokens);
        if !word.is_empty() {
            self.answers.borrow_mut().insert(key, read.clone());
        }
        read
    }

    fn attributes_of(&self, file: usize, tokens: &[Token]) -> Option<Read> {
        let mut ask = Ask::new(true);
        for name in ["class", "className"] {
            self.value(&mut ask, file, tokens, &[Key::Name(name.into())])?;
        }
        for name in ["classList", "class:list"] {
            // Only if there is no such property at all.
            let mut other = Ask::new(false);
            self.value(&mut other, file, tokens, &[Key::Name(name.into())])?;
            if !other.out.strings.is_empty() {
                return None;
            }
        }
        Some(ask.out)
    }

    /// The expression that starts here; also where it ends.
    pub fn read_from(&self, file: usize, start: usize) -> Option<(Read, usize)> {
        let tokens = self.expression(file, start)?;
        let end = tokens.last()?.end;
        Some((self.ask(file, &tokens, false)?, end))
    }

    /// The arguments of the call whose parenthesis is at `open`, those of them
    /// that can be read, and where it ends.
    pub fn arguments(&self, file: usize, open: usize) -> Option<(Vec<Option<Read>>, usize)> {
        let tokens = group(&self.files[file].text, open)?;
        let args = self.split(file, &tokens[1..tokens.len() - 1]);
        let read = args.iter().map(|a| self.ask(file, a, false)).collect();
        Some((read, tokens.last()?.end))
    }

    /// `classes("button", { tone: "danger", size })`: the name, the properties and
    /// the value of each, and where the call ends. The parenthesis is at `open`.
    #[allow(clippy::type_complexity)]
    pub fn helper(
        &self,
        file: usize,
        open: usize,
    ) -> Option<(Span, Vec<(String, Option<Read>)>, usize)> {
        let src = &self.files[file].text;
        let tokens = group(src, open)?;
        let args = self.split(file, &tokens[1..tokens.len() - 1]);
        let (first, more) = args.split_first()?;
        let name = match first {
            [t] if t.kind == Kind::Text => Span::new(t.start + 1, t.end - 1),
            _ => return None,
        };
        let mut out = Vec::new();
        match more {
            [] => {}
            [object]
                if self.is(file, object.first(), "{") && close(object, 0)? == object.len() - 1 =>
            {
                for part in self.split(file, &object[1..object.len() - 1]) {
                    let (key, value) = match part {
                        [key] if key.kind == Kind::Word => (key, part),
                        [key, colon, value @ ..] if self.is(file, Some(colon), ":") => (key, value),
                        _ => return None,
                    };
                    let key = match key.kind {
                        Kind::Word => &src[key.start..key.end],
                        Kind::Text => &src[key.start + 1..key.end - 1],
                        _ => return None,
                    };
                    out.push((key.to_string(), self.ask(file, value, false)));
                }
            }
            _ => return None,
        }
        Some((name, out, tokens.last()?.end))
    }

    /// Is a call of the helper joined with nothing that cannot be read, as in
    /// `clsx(classes("button"), unknown)` or `[classes("button"), unknown]`?
    pub fn alone(&self, file: usize, call: usize) -> bool {
        let Some(code) = self.code(file) else {
            return true;
        };
        let t = self.tokens(file, &code);
        let Some(mut inner) = code.token_at(call) else {
            return true;
        };
        for _ in 0..20 {
            let Some(open) = code.around(inner) else {
                return true;
            };
            let Some(close) = code.close(open) else {
                return false;
            };
            let called = t.kind(open.wrapping_sub(1)) == Some(Kind::Word);
            let list = match t.text(open) {
                "(" if called && self.joins(file, t.before(open, 1)) => true,
                "(" => false,
                "[" => !called,
                _ => return true,
            };
            if t.text(open) == "(" && called && !list {
                return true;
            }
            let parts = self.split(file, &code.tokens[open + 1..close]);
            let fine = |part: &&[Token]| {
                let own = part
                    .first()
                    .is_some_and(|t| t.start <= code.tokens[inner].start)
                    && part
                        .last()
                        .is_some_and(|t| t.end > code.tokens[inner].start);
                let spread = usize::from(self.is(file, part.first(), "..."));
                let part = &part[spread..];
                own || self.is(file, part.first(), "classes")
                    || self.ask(file, part, true).is_some()
            };
            if list && !parts.iter().all(fine) {
                return false;
            }
            inner = open;
        }
        false
    }

    fn ask(&self, file: usize, tokens: &[Token], lists: bool) -> Option<Read> {
        let new = || {
            let mut ask = Ask::new(lists);
            self.value(&mut ask, file, tokens, &[])?;
            Some(ask.out)
        };
        // The same variable is often used in many places.
        let [one] = tokens else { return new() };
        if one.kind != Kind::Word {
            return new();
        }
        let key = (file, self.text(file, one).to_string(), lists);
        if let Some(known) = self.answers.borrow().get(&key) {
            return known.clone();
        }
        let read = new();
        self.answers.borrow_mut().insert(key, read.clone());
        read
    }

    fn text(&self, file: usize, t: &Token) -> &'a str {
        &self.files[file].text[t.start..t.end]
    }

    fn is(&self, file: usize, t: Option<&Token>, text: &str) -> bool {
        t.is_some_and(|t| t.kind != Kind::Text && self.text(file, t) == text)
    }

    /// The expression that starts here, no longer than the code it is in.
    fn expression(&self, file: usize, at: usize) -> Option<Vec<Token>> {
        let src = &self.files[file].text;
        let code = self.code(file);
        let region = code.as_ref().and_then(|c| c.region(at));
        expression(&src[..region.map_or(src.len(), |r| r.span.end)], at)
    }

    /// The parts between commas, without an empty one at the end.
    fn split<'t>(&self, file: usize, tokens: &'t [Token]) -> Vec<&'t [Token]> {
        let mut parts = Vec::new();
        let mut from = 0;
        for i in top(tokens) {
            if self.is(file, tokens.get(i), ",") {
                parts.push(&tokens[from..i]);
                from = i + 1;
            }
        }
        if from < tokens.len() {
            parts.push(&tokens[from..]);
        }
        parts
    }

    /// What an expression gives, or what is in it at the end of a path.
    fn value(&self, ask: &mut Ask, file: usize, tokens: &[Token], path: &[Key]) -> Option<Shape> {
        ask.left = ask.left.checked_sub(1 + tokens.len() / 16)?;
        if ask.depth > 60 || path.len() > 8 {
            return None;
        }
        ask.depth += 1;
        let shape = self.any_value(ask, file, tokens, path);
        ask.depth -= 1;
        shape
    }

    /// The same, where a list is not a list of classes.
    fn plain(&self, ask: &mut Ask, file: usize, tokens: &[Token], path: &[Key]) -> Option<Shape> {
        let lists = std::mem::replace(&mut ask.lists, false);
        let shape = self.value(ask, file, tokens, path);
        ask.lists = lists;
        shape
    }

    fn nothing(ask: &mut Ask) -> Shape {
        ask.out.nothing = true;
        Shape {
            empty: true,
            ..WORD
        }
    }

    /// Without `as const`, `satisfies T` and `!` at the end.
    fn untyped<'t>(&self, file: usize, tokens: &'t [Token]) -> &'t [Token] {
        let typed = |i: &usize| {
            *i > 0
                && tokens[*i].kind == Kind::Word
                && matches!(self.text(file, &tokens[*i]), "as" | "satisfies")
                && !self.is(file, tokens.get(*i - 1), ".")
        };
        let end = top(tokens).into_iter().find(typed);
        let tokens = &tokens[..end.unwrap_or(tokens.len())];
        match tokens.split_last() {
            Some((last, rest)) if self.is(file, Some(last), "!") => rest,
            _ => tokens,
        }
    }

    /// Without the types in `useState<"a" | "b">(…)`.
    fn without_generics(&self, file: usize, tokens: &[Token]) -> Option<Vec<Token>> {
        let is = |i: usize, s: &str| self.is(file, tokens.get(i), s);
        let from = (1..tokens.len()).find(|i| {
            is(*i, "<") && tokens[i - 1].kind == Kind::Word && tokens[*i].start == tokens[i - 1].end
        })?;
        let mut depth = 0;
        for i in from..tokens.len().min(from + 120) {
            match self.text(file, &tokens[i]) {
                "<" => depth += 1,
                ">" => depth -= 1,
                ">>" => depth -= 2,
                "=>" | "(" | "&&" | "||" | "+" | "==" | "===" => return None,
                _ => {}
            }
            if depth <= 0 {
                return (depth == 0 && is(i + 1, "("))
                    .then(|| [&tokens[..from], &tokens[i + 1..]].concat());
            }
        }
        None
    }

    fn any_value(
        &self,
        ask: &mut Ask,
        file: usize,
        tokens: &[Token],
        path: &[Key],
    ) -> Option<Shape> {
        if let Some(tokens) = self.without_generics(file, tokens) {
            return self.value(ask, file, &tokens, path);
        }
        let tokens = self.untyped(file, tokens);
        let first = tokens.first()?;
        let places = top(tokens);
        let op = |i: usize| match tokens[i].kind {
            Kind::Op => self.text(file, &tokens[i]),
            _ => "",
        };
        let find = |ops: &[&str]| -> Vec<usize> {
            let hit = |i: &usize| ops.contains(&op(*i));
            places.iter().copied().filter(hit).collect()
        };
        let odd = |i: &usize| {
            matches!(op(*i), "," | ";" | "=>" | "..." | "++" | "--")
                || (op(*i).ends_with('=') && !compares(op(*i)))
        };
        if places.iter().any(odd) {
            return None;
        }
        if let Some(&q) = find(&["?"]).first() {
            let mut inner = 0;
            let colon = places
                .iter()
                .copied()
                .filter(|i| *i > q)
                .find(|i| match op(*i) {
                    "?" => {
                        inner += 1;
                        false
                    }
                    ":" => {
                        inner -= 1;
                        inner < 0
                    }
                    _ => false,
                })?;
            let yes = self.value(ask, file, &tokens[q + 1..colon], path)?;
            return Some(yes.or(self.value(ask, file, &tokens[colon + 1..], path)?));
        }
        let pieces = |at: Vec<usize>| {
            let ends = at.iter().copied().chain([tokens.len()]);
            let starts = std::iter::once(0).chain(at.iter().map(|i| i + 1));
            starts
                .zip(ends)
                .map(|(a, z)| &tokens[a..z])
                .collect::<Vec<_>>()
        };
        let either = find(&["||", "??"]);
        if !either.is_empty() {
            let mut shape = CLEAN;
            for p in pieces(either) {
                shape = shape.or(self.value(ask, file, p, path)?);
            }
            return Some(shape);
        }
        if let Some(&both) = find(&["&&"]).last() {
            let shape = self.value(ask, file, &tokens[both + 1..], path)?;
            return Some(shape.or(Self::nothing(ask)));
        }
        // `true` and `false` are words for nothing, too.
        let compared = places.iter().any(|i| compares(op(*i)));
        let word = |i: &usize| {
            *i > 0
                && tokens[*i].kind == Kind::Word
                && matches!(self.text(file, &tokens[*i]), "in" | "instanceof")
                && !matches!(op(*i - 1), "." | "?.")
        };
        if compared || places.iter().any(word) || op(0) == "!" {
            return Some(Self::nothing(ask));
        }
        let plus = find(&["+"]);
        if !plus.is_empty() {
            if !path.is_empty() {
                return None;
            }
            let mut shapes = Vec::new();
            for p in pieces(plus) {
                shapes.push(self.plain(ask, file, p, path)?);
            }
            return joined(&shapes);
        }
        let after = match first.kind {
            Kind::Open => close(tokens, 0)? + 1,
            _ => 1,
        };
        if after == tokens.len() {
            return self.whole(ask, file, tokens, path);
        }
        self.chain(ask, file, tokens, after, path)
    }

    /// A string as it is written.
    fn string(&self, ask: &mut Ask, file: usize, span: Span) -> Option<Shape> {
        let text = span.of(&self.files[file].text);
        ask.out.strings.push((file, span));
        let space = |c: Option<char>| c.is_none_or(|c| c.is_ascii_whitespace());
        (!text.contains('\\')).then_some(Shape {
            lead: space(text.chars().next()),
            trail: space(text.chars().next_back()),
            empty: text.trim().is_empty(),
        })
    }

    /// Text with expressions in braces.
    fn mixed(&self, ask: &mut Ask, file: usize, span: Span) -> Option<Shape> {
        let src = &self.files[file].text;
        if span.of(src).contains('&') {
            return None;
        }
        let mut shapes = Vec::new();
        let mut at = span.start;
        while at < span.end {
            let open = src[at..span.end].find('{').map_or(span.end, |p| at + p);
            if open > at {
                shapes.push(self.string(ask, file, Span::new(at, open))?);
            }
            if open == span.end {
                break;
            }
            let tokens = group(&src[..span.end], open)?;
            shapes.push(self.plain(ask, file, &tokens[1..tokens.len() - 1], &[])?);
            at = tokens.last()?.end;
        }
        joined(&shapes)
    }

    /// Something without operators: a literal, a name, or brackets.
    fn whole(&self, ask: &mut Ask, file: usize, base: &[Token], path: &[Key]) -> Option<Shape> {
        let first = &base[0];
        let text = self.text(file, first);
        let length = matches!(path, [Key::Name(k)] if k == "length");
        // A property of a string; its letters would make new words.
        let property = |ask: &mut Ask| match path {
            _ if length => Some(WORD),
            [Key::Name(k), ..] if !k.starts_with(|c: char| c.is_ascii_digit()) => {
                Some(Self::nothing(ask))
            }
            _ => None,
        };
        match first.kind {
            Kind::Text if !path.is_empty() => property(ask),
            Kind::Text => self.string(ask, file, Span::new(first.start + 1, first.end - 1)),
            Kind::Number if !path.is_empty() => Some(Self::nothing(ask)),
            Kind::Number => Some(WORD),
            Kind::Word if ["undefined", "null", "true", "false", "NaN"].contains(&text) => {
                Some(Self::nothing(ask))
            }
            Kind::Word => self.name(ask, file, text, path),
            Kind::Open if text == "(" => self.value(ask, file, &base[1..base.len() - 1], path),
            Kind::Open if text == "`" => {
                if !path.is_empty() {
                    return property(ask);
                }
                let mut shapes = Vec::new();
                let mut i = 1;
                while i < base.len() - 1 {
                    if base[i].kind == Kind::Chunk {
                        let span = Span::new(base[i].start, base[i].end);
                        shapes.push(self.string(ask, file, span)?);
                        i += 1;
                    } else {
                        let end = close(base, i)?;
                        shapes.push(self.plain(ask, file, &base[i + 1..end], &[])?);
                        i = end + 1;
                    }
                }
                joined(&shapes)
            }
            Kind::Open if text == "[" && !path.is_empty() => {
                let place = match &path[0] {
                    Key::Any => true,
                    Key::Name(k) => k.starts_with(|c: char| c.is_ascii_digit()),
                };
                if !place {
                    return if length { Some(WORD) } else { None };
                }
                let mut shape = Self::nothing(ask);
                let mut parts = self.split(file, &base[1..base.len() - 1]);
                if let Key::Name(k) = &path[0]
                    && let Ok(place) = k.parse::<usize>()
                    && !parts
                        .iter()
                        .take(place.saturating_add(1))
                        .any(|p| self.is(file, p.first(), "..."))
                {
                    parts = parts.into_iter().skip(place).take(1).collect();
                }
                for part in parts {
                    if part.is_empty() {
                        continue; // `[, a]`
                    }
                    shape = shape.or(match self.is(file, part.first(), "...") {
                        // Where it ends up is not known.
                        true => {
                            let path = [&[Key::Any], &path[1..]].concat();
                            self.value(ask, file, &part[1..], &path)?
                        }
                        false => self.value(ask, file, part, &path[1..])?,
                    });
                }
                Some(shape)
            }
            Kind::Open if text == "{" && !path.is_empty() => self.object(ask, file, base, path),
            Kind::Open if ask.lists && (text == "[" || text == "{") => {
                self.class_list(ask, file, base)
            }
            _ => None,
        }
    }

    /// What is in an object at the end of a path.
    fn object(&self, ask: &mut Ask, file: usize, base: &[Token], path: &[Key]) -> Option<Shape> {
        let src = &self.files[file].text;
        let mut shape = Self::nothing(ask);
        for part in self.split(file, &base[1..base.len() - 1]) {
            let first = part.first()?;
            if self.is(file, Some(first), "...") {
                shape = shape.or(self.value(ask, file, &part[1..], path)?);
                continue;
            }
            let (key, rest) = match self.is(file, Some(first), "[") {
                true => {
                    let end = close(part, 0)? + 1;
                    (Key::Any, &part[end..])
                }
                false => (key(src, first)?, &part[1..]),
            };
            if key == Key::Name("__proto__".into()) {
                return None;
            }
            let wanted = match (&key, &path[0]) {
                (Key::Name(a), Key::Name(b)) => a == b,
                _ => true,
            };
            let value = match rest {
                [] if first.kind == Kind::Word => part,
                [colon, value @ ..] if self.is(file, Some(colon), ":") => value,
                // A method. `get`, `set` and `async` come before the name.
                [open, ..] if self.is(file, Some(open), "(") && !wanted => continue,
                _ => return None,
            };
            if wanted {
                shape = shape.or(self.value(ask, file, value, &path[1..])?);
            }
        }
        Some(shape)
    }

    /// `[a, { b: on }]`, as joined by `clsx` and Vue.
    fn class_list(&self, ask: &mut Ask, file: usize, base: &[Token]) -> Option<Shape> {
        ask.listed = true;
        let object = self.is(file, base.first(), "{");
        for part in self.split(file, &base[1..base.len() - 1]) {
            if !object {
                self.value(ask, file, part, &[])?;
                continue;
            }
            let (key, rest) = part.split_first()?;
            if !rest.is_empty() && !self.is(file, rest.first(), ":") {
                return None;
            }
            let span = match key.kind {
                Kind::Word | Kind::Number => Span::new(key.start, key.end),
                Kind::Text => Span::new(key.start + 1, key.end - 1),
                _ => return None,
            };
            if span.of(&self.files[file].text).contains('\\') {
                return None;
            }
            ask.out.strings.push((file, span));
        }
        Some(CLEAN)
    }

    /// Something followed by calls or properties, which start at `after`.
    fn chain(
        &self,
        ask: &mut Ask,
        file: usize,
        tokens: &[Token],
        after: usize,
        path: &[Key],
    ) -> Option<Shape> {
        let text = |i: usize| match tokens.get(i) {
            Some(t) if t.kind != Kind::Text => self.text(file, t),
            _ => "",
        };
        let mut i = after;
        // The last piece decides: where it starts, a name, and parentheses.
        let mut last = (after, None, None);
        while i < tokens.len() {
            let start = i;
            if text(i) == "!" {
                i += 1;
            }
            let dot = matches!(text(i), "." | "?.");
            if dot && tokens.get(i + 1)?.kind == Kind::Word {
                let name = i + 1;
                if text(i + 2) == "(" {
                    let end = close(tokens, i + 2)?;
                    last = (start, Some(name), Some((i + 2, end)));
                    i = end + 1;
                } else {
                    last = (start, Some(name), None);
                    i += 2;
                }
                continue;
            }
            if text(i) == "?." {
                i += 1;
            }
            if !matches!(text(i), "[" | "(") {
                return None;
            }
            let end = close(tokens, i)?;
            last = (start, None, Some((i, end)));
            i = end + 1;
        }
        let (start, name, brackets) = last;
        let base = &tokens[..start];
        let longer = |key: Key| [&[key], path].concat();
        let (open, end) = match (name, brackets) {
            // table.key
            (Some(name), None) => {
                // `tone.value` of what a framework keeps up to date.
                let path = longer(Key::Name(text(name).to_string()));
                return self.member(ask, file, base, &path);
            }
            // table[key]
            (None, Some((open, end))) if text(open) == "[" => {
                let key = match &tokens[open + 1..end] {
                    [one] if one.kind != Kind::Word => key(&self.files[file].text, one)?,
                    _ => Key::Any,
                };
                return self.member(ask, file, base, &longer(key));
            }
            (_, Some(brackets)) => brackets,
            _ => return None,
        };
        let args = self.split(file, &tokens[open + 1..end]);
        let base_name = match base {
            [one] if one.kind == Kind::Word => Some(self.text(file, one)),
            _ => None,
        };
        let Some(name) = name else {
            return self.call(ask, file, base_name?, &args, path);
        };
        let first = || args.first().copied();
        match (base_name, text(name)) {
            (Some("React"), hook) => return self.call(ask, file, hook, &args, path),
            (Some("Object"), "freeze") | (Some("Array"), "from") if args.len() == 1 => {
                return self.value(ask, file, first()?, path);
            }
            (Some("Object"), "values") => {
                let path = [&[Key::Any], path.get(1..)?].concat();
                return self.value(ask, file, first()?, &path);
            }
            (Some("Object"), "keys") if path.len() == 1 => return self.keys(ask, file, first()?),
            (Some("Object"), "entries") if path.len() >= 2 => {
                let place = |n: &str| match &path[1] {
                    Key::Any => true,
                    Key::Name(k) => k == n,
                };
                let mut shape = Self::nothing(ask);
                if place("0") && path.len() == 2 {
                    shape = shape.or(self.keys(ask, file, first()?)?);
                }
                if place("1") {
                    let path = [&[Key::Any], &path[2..]].concat();
                    shape = shape.or(self.value(ask, file, first()?, &path)?);
                }
                return Some(shape);
            }
            (Some("Object"), "assign") if !path.is_empty() => {
                let mut shape = Self::nothing(ask);
                for a in &args {
                    if self.is(file, a.first(), "...") {
                        return None;
                    }
                    shape = shape.or(self.value(ask, file, a, path)?);
                }
                return Some(shape);
            }
            (Some("$state"), "raw" | "snapshot") => {
                return self.value(ask, file, first()?, path);
            }
            (Some("$derived"), "by") => return self.given_back(ask, file, first()?, path),
            _ => {}
        }
        let elements = || Some([&[Key::Any], path.get(1..)?].concat());
        match text(name) {
            "trim" | "trimStart" | "trimEnd" if path.is_empty() => {
                let empty = self.plain(ask, file, base, path)?.empty;
                Some(Shape { empty, ..WORD })
            }
            // Case makes no difference to what counts as used.
            "toString" | "toLowerCase" | "toUpperCase" if path.is_empty() => {
                self.plain(ask, file, base, path)
            }
            // [a, b].filter(Boolean).join(" ")
            "join" if path.is_empty() => {
                let [[space]] = args[..] else { return None };
                let inner = self.text(file, space);
                if space.kind != Kind::Text
                    || inner.len() < 3
                    || !inner[1..inner.len() - 1].bytes().all(|c| c == b' ')
                {
                    return None;
                }
                self.plain(ask, file, base, &[Key::Any])?;
                Some(CLEAN)
            }
            "at" | "find" | "findLast" => {
                let shape = self.value(ask, file, base, &longer(Key::Any))?;
                Some(shape.or(Self::nothing(ask)))
            }
            "filter" | "slice" | "toSorted" | "toReversed" if !path.is_empty() => {
                self.value(ask, file, base, &elements()?)
            }
            "map" if !path.is_empty() => {
                let shape = self.given_back(ask, file, first()?, &path[1..])?;
                Some(shape.or(Self::nothing(ask)))
            }
            "includes" | "startsWith" | "endsWith" | "some" | "every" | "has" | "test" => {
                Some(Self::nothing(ask))
            }
            own => self.call_in(ask, file, base, &[Key::Name(own.into())], path),
        }
    }

    /// Call a function that is in an object, or in all that a file exports.
    fn call_in(
        &self,
        ask: &mut Ask,
        file: usize,
        tokens: &[Token],
        place: &[Key],
        path: &[Key],
    ) -> Option<Shape> {
        ask.left = ask.left.checked_sub(1)?;
        let tokens = self.untyped(file, tokens);
        let [key, deeper @ ..] = place else {
            return self.given_back(ask, file, tokens, path);
        };
        let first = tokens.first()?;
        if tokens.len() == 1 && first.kind == Kind::Word {
            return self.call_part(ask, file, self.text(file, first), place, path);
        }
        if close(tokens, 0)? != tokens.len() - 1 {
            return None;
        }
        match self.text(file, first) {
            "(" => self.call_in(ask, file, &tokens[1..tokens.len() - 1], place, path),
            "{" => {
                let src = &self.files[file].text;
                let mut shape = Self::nothing(ask);
                for part in self.split(file, &tokens[1..tokens.len() - 1]) {
                    let (first, rest) = part.split_first()?;
                    let own = self::key(src, first)?;
                    if matches!((&own, key), (Key::Name(a), Key::Name(b)) if a != b) {
                        continue;
                    }
                    shape = shape.or(match rest {
                        [] => self.call_in(ask, file, part, deeper, path)?,
                        [colon, value @ ..] if self.is(file, Some(colon), ":") => {
                            self.call_in(ask, file, value, deeper, path)?
                        }
                        [open, ..] if self.is(file, Some(open), "(") && deeper.is_empty() => {
                            self.returned(ask, file, block_after(src, open.start)?, path)?
                        }
                        _ => return None,
                    });
                }
                Some(shape)
            }
            _ => None,
        }
    }

    /// The same for the object of this name.
    fn call_part(
        &self,
        ask: &mut Ask,
        file: usize,
        name: &str,
        place: &[Key],
        path: &[Key],
    ) -> Option<Shape> {
        self.once(ask, file, format!("{name}() {place:?}"), path, |ask| {
            let known = self.meaning(file, name)?;
            let [m] = &known.meanings[..] else {
                return None;
            };
            ask.out.names.insert((file, name.to_string()));
            let space = matches!(m, Meaning::Import { name, .. } if name == "*");
            if !space && !self.changes(file, name, place)?.none() {
                return None;
            }
            self.call_meant(ask, file, m, place, path)
        })
    }

    fn call_meant(
        &self,
        ask: &mut Ask,
        file: usize,
        m: &Meaning,
        place: &[Key],
        path: &[Key],
    ) -> Option<Shape> {
        match m {
            Meaning::Value(at) => {
                self.call_in(ask, file, &self.expression(file, *at)?, place, path)
            }
            Meaning::Part { whole, steps, .. } => {
                let mut all = Vec::new();
                for step in steps {
                    let Step::Key(key, None) = step else {
                        return None;
                    };
                    all.push(key.clone());
                }
                all.extend_from_slice(place);
                self.call_meant(ask, file, whole, &all, path)
            }
            Meaning::Import { name, from } => {
                let [to] = self.targets(file, from)[..] else {
                    return None;
                };
                let (name, place) = match (name.as_str(), place) {
                    ("*", [Key::Name(name), rest @ ..]) => (name, rest),
                    ("*", _) => return None,
                    _ => (name, place),
                };
                match self.exported(to, name, 0)? {
                    (to, Export::Name(name)) if place.is_empty() => {
                        self.call_own(ask, to, &name, path)
                    }
                    (to, Export::Name(name)) => self.call_part(ask, to, &name, place, path),
                    (to, Export::Value(at)) if place.is_empty() => {
                        self.result(ask, to, &self.expression(to, at)?, path)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// A property of something.
    fn member(&self, ask: &mut Ask, file: usize, base: &[Token], path: &[Key]) -> Option<Shape> {
        if let ([one], [Key::Name(props), rest @ ..]) = (base, path)
            && (self.text(file, one), props.as_str()) == ("Astro", "props")
            && self.code(file)?.language == Language::Astro
        {
            return self.property(ask, file, rest);
        }
        // There may be nothing at that place.
        let shape = self.value(ask, file, base, path)?;
        Some(shape.or(Self::nothing(ask)))
    }

    /// The names of the properties of an object, or the places in a list.
    fn keys(&self, ask: &mut Ask, file: usize, tokens: &[Token]) -> Option<Shape> {
        ask.left = ask.left.checked_sub(1)?;
        let tokens = self.untyped(file, tokens);
        let first = tokens.first()?;
        let text = self.text(file, first);
        if let ([_], Kind::Word) = (tokens, first.kind) {
            if !self.same_names(file, text) {
                return None;
            }
            ask.out.names.insert((file, text.to_string()));
            let known = self.meaning(file, text)?;
            let [meaning] = &known.meanings[..] else {
                return None;
            };
            return match meaning {
                Meaning::Value(at) => self.keys(ask, file, &self.expression(file, *at)?),
                Meaning::Import { name, from } => {
                    let [to] = self.targets(file, from)[..] else {
                        return None;
                    };
                    match self.exported(to, name, 0)? {
                        (to, Export::Name(name)) => {
                            let known = self.meaning(to, &name)?;
                            match &known.meanings[..] {
                                [Meaning::Value(at)] if self.same_names(to, &name) => {
                                    self.keys(ask, to, &self.expression(to, *at)?)
                                }
                                _ => None,
                            }
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
        }
        if first.kind == Kind::Number && tokens.len() == 1 {
            return Some(WORD);
        }
        if first.kind != Kind::Open || close(tokens, 0)? != tokens.len() - 1 {
            return None;
        }
        match text {
            "(" => self.keys(ask, file, &tokens[1..tokens.len() - 1]),
            "[" => Some(WORD),
            "{" => {
                let mut shape = CLEAN;
                for part in self.split(file, &tokens[1..tokens.len() - 1]) {
                    let key = part.first()?;
                    shape = shape.or(match key.kind {
                        Kind::Word if self.is(file, part.get(1), ":") || part.len() == 1 => {
                            self.string(ask, file, Span::new(key.start, key.end))?
                        }
                        Kind::Text => {
                            self.string(ask, file, Span::new(key.start + 1, key.end - 1))?
                        }
                        Kind::Number => WORD,
                        _ if self.is(file, Some(key), "...") => self.keys(ask, file, &part[1..])?,
                        _ => return None,
                    });
                }
                Some(shape)
            }
            _ => None,
        }
    }

    /// Does the object of this name keep the properties it was made with?
    fn same_names(&self, file: usize, name: &str) -> bool {
        self.changes(file, name, &[Key::Any])
            .is_some_and(|c| c.none())
    }

    /// Everything that is written into an object.
    fn written(&self, ask: &mut Ask, changes: &Changes, mut shape: Shape) -> Option<Shape> {
        for w in &changes.values {
            let tokens = self.expression(w.file, w.at)?;
            shape = shape.or(self.plain(ask, w.file, &tokens, &w.path)?);
        }
        if changes.less {
            shape = shape.or(Self::nothing(ask));
        }
        Some(shape)
    }

    /// Look at something only once, and not again while that goes on.
    fn once(
        &self,
        ask: &mut Ask,
        file: usize,
        what: String,
        path: &[Key],
        look: impl FnOnce(&mut Ask) -> Option<Shape>,
    ) -> Option<Shape> {
        let question = (file, what, path.to_vec(), ask.lists);
        if let Some(known) = ask.known.get(&question) {
            // A value made of itself has nothing in it that is not found
            // elsewhere.
            return Some(known.unwrap_or(WORST));
        }
        ask.known.insert(question.clone(), None);
        let shape = look(ask)?;
        ask.known.insert(question, Some(shape));
        Some(shape)
    }

    fn name(&self, ask: &mut Ask, file: usize, name: &str, path: &[Key]) -> Option<Shape> {
        self.once(ask, file, name.to_string(), path, |ask| {
            let known = self.meaning(file, name)?;
            if known.meanings.is_empty() {
                return match (name, self.code(file)?.language) {
                    ("$props", Language::Vue) => self.property(ask, file, path),
                    ("$$props" | "$$restProps", Language::Svelte) => self.property(ask, file, path),
                    _ => None,
                };
            }
            ask.out.names.insert((file, name.to_string()));
            // What a framework keeps up to date is assigned to on purpose.
            let kept = self.kept(file, &known);
            let changes = match path.is_empty() || kept {
                true => Rc::default(),
                false => self.changes(file, name, path)?,
            };
            let moved = changes.path(path);
            let path = &moved[..];
            let listed = std::mem::replace(&mut ask.listed, false);
            let mut shape: Option<Shape> = None;
            for m in &known.meanings {
                let one = if kept {
                    self.kept_value(ask, file, name, m, path)?
                } else {
                    self.stands(ask, file, m, path)?
                };
                shape = Some(shape.map_or(one, |s| s.or(one)));
            }
            if ask.listed {
                let deep = [path, &[Key::Any, Key::Any, Key::Any]].concat();
                let changes = self.changes(file, name, &deep)?;
                if !changes.none() {
                    return None;
                }
            }
            ask.listed |= listed;
            self.written(ask, &changes, shape?)
        })
    }

    /// One thing that a name stands for.
    fn stands(&self, ask: &mut Ask, file: usize, m: &Meaning, path: &[Key]) -> Option<Shape> {
        match m {
            Meaning::Value(at) => {
                let tokens = self.expression(file, *at)?;
                self.value(ask, file, &tokens, path)
            }
            Meaning::Nothing => Some(Self::nothing(ask)),
            Meaning::Each(at) => {
                let tokens = self.expression(file, *at)?;
                self.value(ask, file, &tokens, &[&[Key::Any], path].concat())
            }
            Meaning::Index(at) if path.is_empty() => {
                let tokens = self.expression(file, *at)?;
                self.keys(ask, file, &tokens)
            }
            Meaning::Part {
                whole,
                steps,
                second,
            } => self.part(ask, file, whole, steps, second, path),
            Meaning::Parameter(at, place) => self.given(ask, file, *at, *place, path),
            Meaning::Property(name) => {
                self.property(ask, file, &[&[Key::Name(name.clone())], path].concat())
            }
            Meaning::Enum(open) => {
                let tokens = group(&self.files[file].text, *open)?;
                let mut shape = Self::nothing(ask);
                if path.len() != 1 {
                    return None;
                }
                for part in self.split(file, &tokens[1..tokens.len() - 1]) {
                    shape = shape.or(match part {
                        [_] => WORD, // a number
                        [_, equals, value @ ..] if self.is(file, Some(equals), "=") => {
                            self.value(ask, file, value, &[])?
                        }
                        _ => return None,
                    });
                }
                Some(shape)
            }
            Meaning::Import { name, from } => {
                let targets = self.targets(file, from);
                if targets.is_empty() {
                    return None;
                }
                let mut shape: Option<Shape> = None;
                for to in targets {
                    let one = match (name.as_str(), path) {
                        ("*", [Key::Name(key), rest @ ..]) => self.import(ask, to, key, rest)?,
                        ("*", _) => return None,
                        _ => self.import(ask, to, name, path)?,
                    };
                    shape = Some(shape.map_or(one, |s| s.or(one)));
                }
                shape
            }
            Meaning::Function(_) | Meaning::Index(_) | Meaning::Unknown => None,
        }
    }

    fn import(&self, ask: &mut Ask, file: usize, name: &str, path: &[Key]) -> Option<Shape> {
        match self.exported(file, name, 0)? {
            (to, Export::Name(name)) => self.name(ask, to, &name, path),
            (to, Export::Value(at)) => {
                // Whoever imports it could change it.
                let tokens = self.expression(to, at)?;
                if path.is_empty() {
                    return self.value(ask, to, &tokens, path);
                }
                let changes = self.changes_by(path, |path| self.default_harmless(to, path))?;
                let path = changes.path(path);
                let shape = self.value(ask, to, &tokens, &path)?;
                self.written(ask, &changes, shape)
            }
            (_, Export::Component) => None,
        }
    }

    fn default_harmless(&self, file: usize, path: &[Key]) -> bool {
        self.importers(file, "default").is_some_and(|links| {
            links.iter().all(|l| match &l.taken {
                Taken::Names(names) => names
                    .iter()
                    .filter(|n| n.0 == "default")
                    .all(|n| self.harmless(l.file, &n.1, path)),
                Taken::All => true,
                _ => false,
            })
        })
    }

    /// Part of another value, as a pattern takes it.
    fn part(
        &self,
        ask: &mut Ask,
        file: usize,
        whole: &Meaning,
        steps: &[Step],
        second: &Second,
        path: &[Key],
    ) -> Option<Shape> {
        // What is left of the path after each step, from the last to the first.
        let mut rest = path.to_vec();
        let mut shape: Option<Shape> = None;
        for step in steps.iter().rev() {
            match step {
                Step::Key(key, default) => {
                    if let Some(at) = default {
                        let tokens = self.expression(file, *at)?;
                        let one = self.value(ask, file, &tokens, &rest)?;
                        shape = Some(shape.map_or(one, |s| s.or(one)));
                    }
                    rest.insert(0, key.clone());
                }
                Step::Rest(others) => {
                    if let Some(Key::Name(k)) = rest.first()
                        && others.contains(k)
                    {
                        let none = Self::nothing(ask);
                        return Some(shape.map_or(none, |s| s.or(none)));
                    }
                }
            }
        }
        let one = match whole {
            Meaning::Value(at) if self.state(file, *at).is_some() => {
                self.state_value(ask, file, *at, second, &rest)?
            }
            _ => self.stands(ask, file, whole, &rest)?,
        };
        Some(shape.map_or(one, |s| s.or(one)))
    }

    /// The first argument, if this is `useState(…)` or the like.
    fn state(&self, file: usize, at: usize) -> Option<Vec<Token>> {
        let tokens = self.expression(file, at)?;
        let tokens = self.without_generics(file, &tokens).unwrap_or(tokens);
        let from = match self.is(file, tokens.first(), "React") {
            true => 2,
            false => 0,
        };
        let name = self.text(file, tokens.get(from)?);
        let open = from + 1;
        (STATES.contains(&name)
            && self.outsider(file, name)
            && self.is(file, tokens.get(open), "(")
            && close(&tokens, open)? == tokens.len() - 1)
            .then(|| tokens[open + 1..tokens.len() - 1].to_vec())
    }

    /// `const [value, set] = useState("a")`: what it starts with, and what `set`
    /// is ever called with.
    fn state_value(
        &self,
        ask: &mut Ask,
        file: usize,
        at: usize,
        second: &Second,
        path: &[Key],
    ) -> Option<Shape> {
        let [Key::Name(place), rest @ ..] = path else {
            return None;
        };
        if place != "0" {
            return None;
        }
        let setter = match second {
            Second::None => None,
            Second::Name(name) => Some(name),
            Second::Unknown => return None,
        };
        self.once(ask, file, format!("state {at}"), rest, |ask| {
            let init = self.state(file, at)?;
            let init = self.split(file, &init);
            let mut shape = match init.first() {
                Some(first) => self.updated(ask, file, first, rest)?,
                None => Self::nothing(ask),
            };
            let Some(setter) = setter else {
                return Some(shape);
            };
            let calls = self.changes(file, setter, &[name_key(flow::CALLED)])?;
            for call in &calls.values {
                let args = group(&self.files[call.file].text, call.at)?;
                let args = self.split(call.file, &args[1..args.len() - 1]);
                shape = shape.or(match args.first() {
                    Some(arg) => self.updated(ask, call.file, arg, rest)?,
                    None => Self::nothing(ask),
                });
            }
            Some(shape)
        })
    }

    /// Is this name in the list of what `useEffect` or the like depends on?
    fn dependency(&self, t: &Tokens, i: usize) -> bool {
        let open = t.file.around(i).filter(|o| t.text(*o) == "[");
        let Some(call) = open
            .filter(|o| t.before(*o, 1) == ",")
            .and_then(|o| t.file.around(o))
        else {
            return false;
        };
        t.text(call) == "(" && t.callee(call).is_some_and(|c| t.text(c).starts_with("use"))
    }

    /// A value, or what a function gives when that is what stands there.
    fn updated(&self, ask: &mut Ask, file: usize, arg: &[Token], path: &[Key]) -> Option<Shape> {
        let arrow = top(arg).iter().any(|i| self.is(file, arg.get(*i), "=>"));
        if arrow || self.is(file, arg.first(), "function") {
            return self.given_back(ask, file, arg, path);
        }
        if let [one] = arg
            && one.kind == Kind::Word
            && self.taker(file, self.text(file, one), 0).is_some()
        {
            return self.given_back(ask, file, arg, path);
        }
        self.value(ask, file, arg, path)
    }

    /// The names of `ref("a")` and `computed(…)`.
    fn kept(&self, file: usize, known: &Name) -> bool {
        let own = |m: &Meaning| match m {
            Meaning::Value(at) => self.kept_call(file, *at).is_some(),
            _ => false,
        };
        let fine = |m: &Meaning| matches!(m, Meaning::Value(_) | Meaning::Property(_));
        known.meanings.iter().any(own) && known.meanings.iter().all(fine)
    }

    /// The function and its first argument.
    fn kept_call(&self, file: usize, at: usize) -> Option<(&'a str, Vec<Token>)> {
        let tokens = self.expression(file, at)?;
        let tokens = self.without_generics(file, &tokens).unwrap_or(tokens);
        let name = self.text(file, tokens.first()?);
        let calls = (REFS.contains(&name) || ["computed", "useComputed"].contains(&name))
            && self.outsider(file, name)
            && self.is(file, tokens.get(1), "(")
            && close(&tokens, 1)? == tokens.len() - 1;
        calls.then(|| (name, tokens[2..tokens.len() - 1].to_vec()))
    }

    fn kept_value(
        &self,
        ask: &mut Ask,
        file: usize,
        name: &str,
        m: &Meaning,
        path: &[Key],
    ) -> Option<Shape> {
        let Meaning::Value(at) = m else {
            return self.stands(ask, file, m, path);
        };
        let Some((function, arg)) = self.kept_call(file, *at) else {
            // Something assigned to it, which is looked at below.
            return Some(Self::nothing(ask));
        };
        let path = match path {
            [Key::Name(value), rest @ ..] if value == "value" => rest,
            _ => path,
        };
        let known = self.meaning(file, name)?;
        let code = self.code(file)?;
        let t = self.tokens(file, &code);
        if function == "computed" || function == "useComputed" {
            // Templates write `tone`, scripts `tone.value`.
            if path.is_empty() {
                return self.given_back(ask, file, &arg, path);
            }
            let changes = self.changes(file, name, &under(name_key("value"), path))?;
            let path = changes.path(path);
            let shape = self.given_back(ask, file, &arg, &path)?;
            return self.written(ask, &changes, shape);
        }
        if function == "customRef" || !known.exported.is_empty() {
            return None;
        }
        let mut changes = Changes::default();
        let mut values = Vec::new();
        for &i in &known.used {
            let template = code.region(t.all()[i].start).is_some_and(|r| r.template);
            let value = t.text(i + 1) == "." && t.text(i + 2) == "value";
            let at = if value { i + 3 } else { i + 1 };
            let own = self.files[file].path.ends_with(".vue") && template;
            if !value && !own {
                let call = t.callee(i.wrapping_sub(1));
                let watched = t.before(i, 1) == "("
                    && call.is_some_and(|c| ["watch", "unref", "toValue"].contains(&t.text(c)));
                if watched || self.dependency(&t, i) {
                    continue;
                }
                return None;
            }
            match t.text(at) {
                "=" | "||=" | "&&=" | "??=" => {
                    let start = t.all().get(at + 1)?.start;
                    values.push(self.expression(file, start)?);
                }
                op if op.ends_with('=') && !compares(op) => return None,
                "++" | "--" => return None,
                // Something inside is changed, or it is given to others.
                _ if !path.is_empty() => {
                    let more = self.changes_by(path, |p| self.follow(file, &t, i, at, p))?;
                    changes.add(&more);
                }
                _ if matches!(t.before(i, 1), "++" | "--") => return None,
                _ => {}
            }
        }
        if let Some(first) = self.split(file, &arg).first() {
            values.push(first.to_vec());
        }
        let mut shape = match arg.is_empty() {
            true => Self::nothing(ask),
            false => WORD,
        };
        let path = changes.path(path);
        for tokens in values {
            shape = shape.or(self.value(ask, file, &tokens, &path)?);
        }
        self.written(ask, &changes, shape)
    }

    /// What a function gives that is written here or known by its name.
    fn given_back(
        &self,
        ask: &mut Ask,
        file: usize,
        function: &[Token],
        path: &[Key],
    ) -> Option<Shape> {
        if let [one] = function
            && one.kind == Kind::Word
        {
            let name = self.text(file, one);
            if ["String", "Boolean", "Number"].contains(&name) {
                return None;
            }
            return self.call_own(ask, file, name, path);
        }
        self.result(ask, file, function, path)
    }

    /// Does a file import this name from a package, or not say where it is from?
    fn outsider(&self, file: usize, name: &str) -> bool {
        self.meaning(file, name).is_some_and(|k| self.outside(&k))
    }

    fn outside(&self, known: &Name) -> bool {
        let import = |m: &Meaning| match m {
            Meaning::Import { from, .. } => {
                !from.starts_with('.') && !from.starts_with('/') && !from.contains("@/")
            }
            _ => false,
        };
        known.meanings.iter().all(import)
    }

    /// Does this function do no more than join the classes that it is given? It is
    /// `clsx` or the like, or what many projects make of that and call `cn`.
    fn joins(&self, file: usize, name: &str) -> bool {
        let key = (file, name.to_string());
        if let Some(known) = self.joins.borrow().get(&key) {
            return *known;
        }
        // Not one that calls itself.
        self.joins.borrow_mut().insert(key.clone(), false);
        let known = self.meaning(file, name);
        let package = match known.as_ref().map(|k| &k.meanings[..]) {
            Some([Meaning::Import { name, from }]) => {
                JOINERS.contains(&from.as_str())
                    || (from == "tailwind-merge" && ["twMerge", "twJoin"].contains(&&name[..]))
            }
            _ => false,
        };
        let joins = package
            || match self.taker(file, name, 0) {
                Some(flow::Taker::Function(f, at)) => self.only_joins(f, at).unwrap_or(false),
                _ => false,
            };
        self.joins.borrow_mut().insert(key, joins);
        joins
    }

    /// `(...inputs) => merge(clsx(inputs))`
    fn only_joins(&self, file: usize, at: usize) -> Option<bool> {
        let code = self.code(file)?;
        let t = self.tokens(file, &code);
        let open = code.token_at(at)?;
        let close = code.close(open)?;
        let more = (open + 1..close).any(|i| t.text(i) == "," && code.around(i) == Some(open));
        if t.text(open + 1) != "..." || t.kind(open + 2)? != Kind::Word || more {
            return Some(false);
        }
        let given = t.text(open + 2);
        let arrow = (close + 1..close + 20).find(|i| t.text(*i) == "=>");
        let function = (1..=2).any(|n| t.before(open, n) == "function");
        let block = match (arrow, function) {
            (_, true) => code.token_at(block_after(t.src, at)?)?,
            (Some(arrow), _) => arrow + 1,
            _ => return None,
        };
        let start = match t.text(block) {
            // Only that.
            "{" if t.text(block + 1) == "return" => block + 2,
            "{" => return Some(false),
            _ => block,
        };
        let value = self.expression(file, t.all().get(start)?.start)?;
        if t.text(block) == "{" {
            let end = code.token_at(value.last()?.start)? + 1;
            if t.text(end) != "}" && !(t.text(end) == ";" && t.text(end + 1) == "}") {
                return Some(false);
            }
        }
        Some(self.joined_only(file, &value, given))
    }

    fn joined_only(&self, file: usize, tokens: &[Token], given: &str) -> bool {
        let text: Vec<&str> = tokens.iter().map(|t| self.text(file, t)).collect();
        if text == [given] || text == ["...", given] {
            return true;
        }
        // `inputs.filter(Boolean).join(" ")`
        let mut rest = match text.strip_prefix(&[given][..]) {
            Some(rest) => rest,
            None => &[],
        };
        for part in [
            &[".", "flat", "(", ")"][..],
            &[".", "filter", "(", "Boolean", ")"],
        ] {
            rest = rest.strip_prefix(part).unwrap_or(rest);
        }
        if let [".", "join", "(", "\" \"" | "' '", ")"] = rest {
            return true;
        }
        let (Some(name), Some(&"("), Some(&")")) = (text.first(), text.get(1), text.last()) else {
            return false;
        };
        close(tokens, 1) == Some(tokens.len() - 1)
            && tokens[0].kind == Kind::Word
            && self.joins(file, name)
            && self
                .split(file, &tokens[2..tokens.len() - 1])
                .iter()
                .all(|a| self.joined_only(file, a, given))
    }

    fn call(
        &self,
        ask: &mut Ask,
        file: usize,
        name: &str,
        args: &[&[Token]],
        path: &[Key],
    ) -> Option<Shape> {
        let known = self.meaning(file, name)?;
        if self.joins(file, name) {
            if !path.is_empty() {
                return None;
            }
            ask.out.names.insert((file, name.to_string()));
            let lists = std::mem::replace(&mut ask.lists, true);
            for a in args {
                let spread = usize::from(self.is(file, a.first(), "..."));
                self.value(ask, file, &a[spread..], &[])?;
            }
            ask.lists = lists;
            return Some(CLEAN);
        }
        if self.outside(&known) {
            let first = args.first().copied();
            return match name {
                "Boolean" => Some(Self::nothing(ask)),
                "Number" | "parseInt" => Some(WORD),
                "toRefs" => {
                    // `toRefs(props).tone.value`
                    let mut path = path.to_vec();
                    if matches!(path.get(1), Some(Key::Name(k)) if k == "value") {
                        path.remove(1);
                    }
                    self.value(ask, file, first?, &path)
                }
                "splitProps" => {
                    let [_, rest @ ..] = path else { return None };
                    self.value(ask, file, first?, rest)
                }
                "mergeProps" => {
                    let mut shape = Self::nothing(ask);
                    for a in args {
                        if self.is(file, a.first(), "...") || path.is_empty() {
                            return None;
                        }
                        shape = shape.or(self.value(ask, file, a, path)?);
                    }
                    Some(shape)
                }
                "$props" | "defineProps" | "withDefaults" => self.property(ask, file, path),
                "useMemo" | "createMemo" if !path.is_empty() || name == "useMemo" => {
                    self.given_back(ask, file, first?, path)
                }
                _ if SAME.contains(&name) => match first {
                    Some(first) => self.value(ask, file, first, path),
                    None => Some(Self::nothing(ask)),
                },
                _ => None,
            };
        }
        // `tone()` of a signal.
        if args.is_empty()
            && let [m] = &known.meanings[..]
            && let Some(shape) = self.signal(ask, file, name, m, path)
        {
            return shape;
        }
        self.call_own(ask, file, name, path)
    }

    /// `const [tone, setTone] = createSignal("a")`, or a memo.
    fn signal(
        &self,
        ask: &mut Ask,
        file: usize,
        name: &str,
        m: &Meaning,
        path: &[Key],
    ) -> Option<Option<Shape>> {
        let named = |at: usize, names: &[&str]| {
            let tokens = self.expression(file, at);
            tokens.is_some_and(|t| {
                t.first()
                    .is_some_and(|t| names.contains(&self.text(file, t)))
                    && self.outsider(file, self.text(file, &t[0]))
            })
        };
        match m {
            Meaning::Part { whole, .. } => match **whole {
                Meaning::Value(at) if named(at, &STATES[1..]) => {
                    ask.out.names.insert((file, name.to_string()));
                    let Some(changes) = self.changes(file, name, path) else {
                        return Some(None);
                    };
                    let shape = self.stands(ask, file, m, &changes.path(path));
                    Some(shape.and_then(|s| self.written(ask, &changes, s)))
                }
                _ => None,
            },
            Meaning::Value(at) if named(*at, &["createMemo"]) => {
                ask.out.names.insert((file, name.to_string()));
                let tokens = self.expression(file, *at)?;
                let tokens = self.without_generics(file, &tokens).unwrap_or(tokens);
                let changes = self.changes(file, name, path);
                let Some(changes) = changes.filter(|_| close(&tokens, 1) == Some(tokens.len() - 1))
                else {
                    return Some(None);
                };
                let args = self.split(file, &tokens[2..tokens.len() - 1]);
                let shape = self.given_back(ask, file, args.first()?, &changes.path(path));
                Some(shape.and_then(|s| self.written(ask, &changes, s)))
            }
            _ => None,
        }
    }

    /// The result of a function of the project.
    fn call_own(&self, ask: &mut Ask, file: usize, name: &str, path: &[Key]) -> Option<Shape> {
        self.once(ask, file, format!("{name}()"), path, |ask| {
            let known = self.meaning(file, name)?;
            ask.out.names.insert((file, name.to_string()));
            let mut shape: Option<Shape> = None;
            for m in &known.meanings {
                let one = match m {
                    Meaning::Function(open) => {
                        let code = self.code(file)?;
                        let t = self.tokens(file, &code);
                        let i = code.token_at(*open)?;
                        // It gives a promise, or many values.
                        let head: Vec<&str> = (1..=4).map(|n| t.before(i, n)).collect();
                        if head.contains(&"async") || head.contains(&"*") {
                            return None;
                        }
                        let src = &self.files[file].text;
                        self.returned(ask, file, block_after(src, *open)?, path)?
                    }
                    Meaning::Value(at) => {
                        let tokens = self.expression(file, *at)?;
                        self.result(ask, file, &tokens, path)?
                    }
                    Meaning::Import { name, from } => {
                        let [to] = self.targets(file, from)[..] else {
                            return None;
                        };
                        match self.exported(to, name, 0)? {
                            (to, Export::Name(name)) => self.call_own(ask, to, &name, path)?,
                            (to, Export::Value(at)) => {
                                let tokens = self.expression(to, at)?;
                                self.result(ask, to, &tokens, path)?
                            }
                            _ => return None,
                        }
                    }
                    Meaning::Part { .. } => self.call_meant(ask, file, m, &[], path)?,
                    _ => return None,
                };
                shape = Some(shape.map_or(one, |s| s.or(one)));
            }
            shape
        })
    }

    /// What a function gives that is written here.
    fn result(&self, ask: &mut Ask, file: usize, tokens: &[Token], path: &[Key]) -> Option<Shape> {
        let src = &self.files[file].text;
        if self.is(file, tokens.first(), "function") {
            let open = tokens
                .iter()
                .take(3)
                .position(|t| self.is(file, Some(t), "("))?;
            if tokens[..open].iter().any(|t| self.is(file, Some(t), "*")) {
                return None;
            }
            return self.returned(ask, file, block_after(src, tokens[open].start)?, path);
        }
        let arrow = |i: &usize| self.is(file, tokens.get(*i), "=>");
        let arrow = top(tokens).into_iter().find(arrow)?;
        let plain = arrow == 1 || self.is(file, tokens.first(), "(");
        let body = tokens.get(arrow + 1..).filter(|b| plain && !b.is_empty())?;
        if !self.is(file, body.first(), "{") {
            return self.value(ask, file, body, path);
        }
        self.returned(ask, file, body[0].start, path)
    }

    /// What is returned from a block.
    fn returned(&self, ask: &mut Ask, file: usize, block: usize, path: &[Key]) -> Option<Shape> {
        let mut shape = Self::nothing(ask);
        for value in self.returns(file, block)? {
            shape = shape.or(self.value(ask, file, &value, path)?);
        }
        Some(shape)
    }

    fn returns(&self, file: usize, block: usize) -> Option<Vec<Vec<Token>>> {
        let src = &self.files[file].text;
        // Those of functions inside count too, which is more than needed.
        let tokens = group(src, block)?;
        let end = tokens.last()?.end;
        let returns: Vec<usize> = (1..tokens.len())
            .filter(|i| {
                self.is(file, tokens.get(*i), "return") && !self.is(file, tokens.get(i - 1), ".")
            })
            .collect();
        // Any other could be one that was not recognized.
        if words(&src[block..end], "return").count() != returns.len() {
            return None;
        }
        let mut out = Vec::new();
        for i in returns {
            let next = tokens[i + 1];
            if next.line || matches!(self.text(file, &next), ";" | "}") {
                continue;
            }
            out.push(expression(src, next.start)?);
        }
        Some(out)
    }

    // -----------------------------------------------------------------------
    // Names
    // -----------------------------------------------------------------------

    fn code(&self, file: usize) -> Option<Rc<File>> {
        if let Some(known) = self.code.borrow().get(&file) {
            return known.clone();
        }
        let source = &self.files[file];
        let new = language(source).map(|l| Rc::new(File::new(source, l)));
        self.code.borrow_mut().insert(file, new.clone());
        new
    }

    fn tokens<'f>(&'f self, file: usize, code: &'f File) -> Tokens<'f> {
        Tokens {
            src: &self.files[file].text,
            file: code,
        }
    }

    /// Files that have this word in them.
    fn with_word(&self, name: &str) -> &[usize] {
        let all = self.words.get_or_init(|| {
            let mut out: HashMap<&str, Vec<usize>> = HashMap::new();
            for (i, f) in self.files.iter().enumerate() {
                for (_, w) in all_words(&f.text) {
                    let list = out.entry(w).or_default();
                    if list.last() != Some(&i) {
                        list.push(i);
                    }
                }
            }
            out
        });
        all.get(name).map_or(&[], Vec::as_slice)
    }

    /// Could a file that is not read here use something of a script?
    fn may_run(&self, file: usize) -> bool {
        let data = [
            ".css", ".md", ".json", ".svg", ".txt", ".yml", ".yaml", ".toml", ".lock", ".snap",
        ];
        !data.iter().any(|e| self.files[file].path.ends_with(e))
    }

    fn meaning(&self, file: usize, name: &str) -> Option<Rc<Name>> {
        let key = (file, name.to_string());
        if let Some(known) = self.names.borrow().get(&key) {
            return known.clone();
        }
        let new = self.meanings(file, name).map(Rc::new);
        self.names.borrow_mut().insert(key, new.clone());
        new
    }

    /// Places of a name in the tokens. `None` when it also stands where it could
    /// not be told what it is.
    fn places(&self, file: usize, code: &File, name: &str) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        // Text between tags may have been taken for a script.
        let loose = matches!(code.language, Language::Script | Language::Astro);
        for &i in code.words(name) {
            let after = code.tokens.partition_point(|t| t.start <= i);
            // Not the one that keeps regions apart.
            let token = after.checked_sub(1).map(|t| code.tokens[t]);
            match token.filter(|t| i < t.end) {
                Some(t) if t.kind == Kind::Word && t.start == i => out.push(after - 1),
                // Text that holds no code, even if it was not text after all.
                Some(t) if t.kind != Kind::Word => {
                    if loose && self.text(file, &t).contains(['=', '(', '{', '}']) {
                        return None;
                    }
                }
                Some(_) => {}
                None => {
                    let after = code.comments.partition_point(|c| c.start <= i);
                    let inside = after > 0 && i < code.comments[after - 1].end;
                    let region = code.region(i).is_some_and(|r| i < r.span.end);
                    if !inside && region {
                        return None;
                    }
                }
            }
        }
        Some(out)
    }

    fn meanings(&self, file: usize, name: &str) -> Option<Name> {
        let code = self.code(file)?;
        if code.broken {
            return None;
        }
        let mut out = Name::default();
        let mut assigned = Vec::new();
        let mut fixed = true;
        let mut functions = true;
        let mut property = false;
        let mut in_script = false;
        let mut scopes: Vec<(usize, usize)> = Vec::new();
        let t = self.tokens(file, &code);
        for i in self.places(file, &code, name)? {
            let region = code.region(code.tokens[i].start);
            let template = region.is_some_and(|r| r.template);
            in_script |= !template;
            match t.role(i) {
                Role::Other => property |= !template,
                Role::Used => {
                    property |= !template && t.text(i + 1) == "?";
                    out.used.push(i);
                }
                Role::Exported(name) => out.exported.push(name),
                Role::Declared {
                    meaning,
                    constant,
                    exported,
                } => {
                    if scopes.first() != Some(&EVERYWHERE) {
                        match self.scope(file, &t, i) {
                            EVERYWHERE => scopes = vec![EVERYWHERE],
                            scope => scopes.push(scope),
                        }
                    }
                    fixed &= constant;
                    functions &= matches!(meaning, Meaning::Function(_));
                    out.exported.extend(exported);
                    out.meanings.push(meaning);
                }
                Role::Assigned(at) => {
                    fixed &= !template;
                    out.used.push(i);
                    assigned.push(Meaning::Value(at));
                }
                Role::Changed => {
                    out.used.push(i);
                    fixed = false;
                    assigned.push(Meaning::Unknown);
                }
                Role::Unclear => return None,
            }
        }
        let declared = !out.meanings.is_empty();
        // Where none of them can be seen, it is a variable of somebody else.
        let seen = |i: &usize| scopes.iter().any(|(from, to)| from <= i && i <= to);
        let outside = declared && !out.used.iter().all(|i| seen(i) || t.is_prose(*i));
        if !fixed {
            out.meanings.extend(assigned);
        }
        match code.language {
            // `defineProps<{ tone: Tone }>()` makes `tone` known in the markup.
            Language::Vue if !code.words("defineProps").is_empty() => {
                let text = |t: &Token| {
                    t.kind == Kind::Text && self.text(file, t).trim_matches(['"', '\'']) == name
                };
                in_script |= code.words(name).iter().any(|i| {
                    code.region(*i).is_some_and(|r| !r.template) && code.token_at(*i).is_none()
                });
                property |= code.tokens.iter().any(text);
                // What a tool imports on its own is no property.
                let called = !declared
                    && out.used.iter().any(|i| {
                        let region = code.region(code.tokens[*i].start);
                        matches!(t.text(i + 1), "(" | "<") && region.is_some_and(|r| !r.template)
                    });
                if in_script && !called && property {
                    out.meanings.push(Meaning::Property(name.to_string()));
                }
            }
            // `export let tone`
            Language::Svelte if declared && !fixed && !functions => {
                for e in &out.exported {
                    out.meanings.push(Meaning::Property(e.clone()));
                }
            }
            _ => {}
        }
        let property = |m: &Meaning| matches!(m, Meaning::Property(_));
        if outside && !out.meanings.iter().any(property) {
            out.meanings.push(Meaning::Unknown);
        }
        if !declared && !matches!(out.meanings.first(), Some(Meaning::Property(_))) {
            // A variable of somebody else.
            out.meanings.clear();
        }
        // Too many are not worth it, and could take long.
        (out.meanings.len() <= 64).then_some(out)
    }

    /// The tokens among which the name can be seen that is declared at this one.
    /// It may be less than that.
    fn scope(&self, file: usize, t: &Tokens, i: usize) -> (usize, usize) {
        let code = t.file;
        let at = t.all()[i].start;
        if code.region(at).is_some_and(|r| r.template) && code.language != Language::Astro {
            return EVERYWHERE;
        }
        let end = |first: usize| {
            let whole = self.expression(file, t.all()[first].start)?;
            code.token_at(whole.last()?.start)
        };
        if t.text(i + 1) == "=>" {
            return (i, end(i).unwrap_or(i));
        }
        // Out of the pattern that it is in.
        let mut inner = i;
        loop {
            let Some(open) = code.around(inner) else {
                return EVERYWHERE;
            };
            let Some(close) = code.close(open) else {
                return (i, i);
            };
            match t.text(open) {
                "(" if matches!(t.before(open, 1), "for" | "await") => {
                    // The loop, and all that is around it.
                    inner = open;
                }
                "(" if t.parameters(open) => {
                    let arrow = (close + 1..close + 60).find(|k| t.text(*k) == "=>");
                    let block = block_after(t.src, t.all()[open].start);
                    let block = block.and_then(|b| code.token_at(b));
                    let close = |b: usize| code.close(b).unwrap_or(b);
                    // `(a): b => c`, unless a block comes first.
                    return match (arrow, block) {
                        (Some(a), b)
                            if b.is_none_or(|b| a < b) && t.before(open, 1) != "function" =>
                        {
                            match t.text(a + 1) {
                                "{" => (open, close(a + 1)),
                                _ => (open, end(a + 1).unwrap_or(a)),
                            }
                        }
                        (_, Some(b)) => (open, close(b)),
                        _ => (open, open),
                    };
                }
                "{" | "[" if t.pattern(open) => inner = open,
                // `import { a }`
                "{" if t.before(open, 1) == "import" || t.text(close + 1) == "from" => {
                    return EVERYWHERE;
                }
                _ => return (open, close),
            }
        }
    }

    /// Strings that go nowhere else than into these expressions.
    pub fn confined(&self, reads: &[(usize, Span, Read)]) -> BTreeSet<(usize, usize, usize)> {
        let mut names: BTreeSet<&(usize, String)> = reads.iter().flat_map(|r| &r.2.names).collect();
        let whole = |t: &[Token]| Some(Span::new(t.first()?.start, t.last()?.end));
        // Only what a function returns goes where it is called.
        let returned = |file: usize, block: usize| -> Vec<Span> {
            let values = self.returns(file, block).unwrap_or_default();
            values.iter().filter_map(|v| whole(v)).collect()
        };
        let spans_of = |file: usize, m: &Meaning| -> Vec<Span> {
            let src = &self.files[file].text;
            match m {
                Meaning::Value(at) => {
                    let Some(tokens) = self.expression(file, *at) else {
                        return Vec::new();
                    };
                    let is = |i: usize, s: &str| self.is(file, tokens.get(i), s);
                    let arrow = top(&tokens).into_iter().find(|i| is(*i, "=>"));
                    if is(0, "function") {
                        let open = tokens.iter().find(|t| self.is(file, Some(t), "("));
                        let block = open.and_then(|o| block_after(src, o.start));
                        return block.map_or(Vec::new(), |b| returned(file, b));
                    }
                    match arrow {
                        Some(a) if is(a + 1, "{") => returned(file, tokens[a + 1].start),
                        Some(a) => whole(&tokens[a + 1..]).into_iter().collect(),
                        None => whole(&tokens).into_iter().collect(),
                    }
                }
                Meaning::Function(open) => {
                    block_after(src, *open).map_or(Vec::new(), |b| returned(file, b))
                }
                _ => Vec::new(),
            }
        };
        let mut known: HashMap<&(usize, String), Vec<Span>> = HashMap::new();
        for name in &names {
            let meanings = self.meaning(name.0, &name.1);
            let all = meanings.iter().flat_map(|k| &k.meanings);
            known.insert(name, all.flat_map(|m| spans_of(name.0, m)).collect());
        }
        loop {
            let mut spans: HashMap<usize, Vec<Span>> = HashMap::new();
            for (file, span, _) in reads {
                spans.entry(*file).or_default().push(*span);
            }
            for name in &names {
                spans.entry(name.0).or_default().extend(&known[name]);
            }
            for s in spans.values_mut() {
                s.sort_by_key(|s| (s.start, s.end));
                // Without those inside others, so that one look is enough.
                let mut end = 0;
                s.retain(|s| {
                    let new = s.end > end;
                    end = end.max(s.end);
                    new
                });
            }
            let inside = |file: usize, i: usize| {
                spans.get(&file).is_some_and(|s| {
                    let after = s.partition_point(|s| s.start <= i);
                    after > 0 && i < s[after - 1].end
                })
            };
            let before = names.len();
            names.retain(|(file, name)| {
                let (Some(code), Some(k)) = (self.code(*file), self.meaning(*file, name)) else {
                    return false;
                };
                let used = |i: &usize| inside(*file, code.tokens[*i].start);
                k.exported.is_empty() && k.used.iter().all(used)
            });
            if names.len() == before {
                let strings = reads.iter().flat_map(|r| &r.2.strings);
                return strings
                    .filter(|(file, s)| inside(*file, s.start))
                    .map(|(file, s)| (*file, s.start, s.end))
                    .collect();
            }
        }
    }
}

impl Ask {
    fn new(lists: bool) -> Ask {
        Ask {
            out: Read::default(),
            depth: 0,
            left: 6000,
            known: HashMap::new(),
            lists,
            listed: false,
        }
    }
}

/// Pieces next to each other. `None` when two could make a new word.
fn joined(shapes: &[Shape]) -> Option<Shape> {
    let mut out = CLEAN;
    // The end of what may come right before.
    let mut trail = true;
    let mut start = true;
    for s in shapes {
        if !trail && !s.lead {
            return None;
        }
        if start {
            out.lead &= s.lead;
        }
        start &= s.empty;
        trail = s.trail && (trail || !s.empty);
        out.empty &= s.empty;
    }
    out.trail = trail;
    Some(out)
}
