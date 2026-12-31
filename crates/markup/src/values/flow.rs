//! What else can be in a table than what it was made with?
//!
//! Objects are followed to wherever they are given another name, and everything
//! that is written into them on the way is collected. A path says where in the
//! object the string is that somebody asked for: what happens elsewhere in it
//! makes no difference, and a string itself cannot be changed.
//!
//! The names of an object make a graph. Every check here looks at one name in it
//! and notes the next ones; `changes` goes through all of them.

use super::Values;
use super::calls::*;
use super::code::*;
use super::lexer::*;
use super::links::*;
use super::roles::*;
use std::collections::HashSet;
use std::rc::Rc;

/// A function, by where its parameters start.
pub(super) enum Taker {
    Function(usize, usize),
    Component(usize),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Node {
    file: usize,
    name: String,
    /// Not the name, but what the function of this name gives.
    result: bool,
    path: Vec<Key>,
}

/// What was found out about one name.
#[derive(Default)]
pub(super) struct Found {
    next: Vec<Node>,
    changes: Changes,
}

/// A value that is written into an object.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Written {
    pub file: usize,
    /// Where it starts.
    pub at: usize,
    /// Where in it the string is.
    pub path: Vec<Key>,
}

/// What happens to an object.
#[derive(Clone, Default)]
pub(super) struct Changes {
    pub values: Vec<Written>,
    /// The elements of a list change places.
    moved: bool,
    /// Something is taken out.
    pub less: bool,
}

impl Changes {
    pub fn none(&self) -> bool {
        self.values.is_empty() && !self.moved && !self.less
    }

    /// Where something can be that was at the end of this path.
    pub fn path(&self, path: &[Key]) -> Vec<Key> {
        match self.moved {
            true => anywhere(path),
            false => path.to_vec(),
        }
    }

    pub fn add(&mut self, other: &Changes) {
        self.values.extend(other.values.iter().cloned());
        self.moved |= other.moved;
        self.less |= other.less;
    }
}

/// Any place in a list for those in this path.
fn anywhere(path: &[Key]) -> Vec<Key> {
    let place = |k: &Key| match k {
        Key::Name(n) if is_place(n) => Key::Any,
        k => k.clone(),
    };
    path.iter().map(place).collect()
}

fn is_place(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_digit())
}

/// At the end of a path, it stands for calls of the function that is there. What
/// is collected then are the parentheses of these calls.
pub(super) const CALLED: &str = "()";

fn is_function(path: &[Key]) -> bool {
    matches!(path.last(), Some(Key::Name(k)) if k == CALLED)
}

pub(super) fn name_key(name: &str) -> Key {
    Key::Name(name.to_string())
}

/// This key before a path.
pub(super) fn under(key: Key, path: &[Key]) -> Vec<Key> {
    let mut out = Vec::with_capacity(path.len() + 1);
    out.push(key);
    out.extend_from_slice(path);
    out
}

/// The same element at any place in a list.
fn somewhere(path: &[Key]) -> Vec<Key> {
    under(Key::Any, path.get(1..).unwrap_or(&[]))
}

/// Take a function with one parameter and give what it gives.
pub(super) const KEEPS: [&str; 5] = ["useMemo", "createMemo", "computed", "useComputed", "by"];

/// These make objects whose value is in `value`, and which some frameworks let
/// everybody use as if they were that value.
const REFS: [&str; 10] = [
    "ref",
    "shallowRef",
    "customRef",
    "toRef",
    "toRefs",
    "computed",
    "useComputed",
    "signal",
    "useSignal",
    "storeToRefs",
];

const MAX_LEVELS: usize = 6;

/// More names than this for one object are not followed.
const MAX_NAMES: usize = 2000;

impl Values<'_> {
    /// Everything that is written into the object of this name at the end of a
    /// path. `None` when that cannot be told.
    pub(super) fn changes(&self, file: usize, name: &str, path: &[Key]) -> Option<Rc<Changes>> {
        let node = Node {
            file,
            name: name.to_string(),
            result: false,
            path: path.to_vec(),
        };
        if let Some(known) = self.changes.borrow().get(&node) {
            return known.clone();
        }
        let new = self.changes_by(path, |path| self.harmless(file, name, path));
        let new = new.map(Rc::new);
        self.changes.borrow_mut().insert(node, new.clone());
        new
    }

    /// The same for all that a check comes across.
    pub(super) fn changes_by(
        &self,
        path: &[Key],
        check: impl Fn(&[Key]) -> bool,
    ) -> Option<Changes> {
        let out = self.gather(|| check(path))?;
        let free = anywhere(path);
        if !out.moved || free == path {
            return Some(out);
        }
        // What is written to another place could end up here.
        let mut out = self.gather(|| check(&free))?;
        out.moved = true;
        Some(out)
    }

    fn gather(&self, check: impl FnOnce() -> bool) -> Option<Changes> {
        let first = self.look(check)?;
        let mut out = first.changes;
        let mut open = first.next;
        let mut seen: HashSet<Node> = HashSet::new();
        while let Some(node) = open.pop() {
            if !seen.insert(node.clone()) {
                continue;
            }
            if seen.len() > MAX_NAMES {
                return None;
            }
            let known = self.nodes.borrow().get(&node).cloned();
            let found = match known {
                Some(found) => found,
                None => {
                    let found = self.look(|| match node.result {
                        true => self.results_harmless(node.file, &node.name, &node.path),
                        false => self.is_harmless(node.file, &node.name, &node.path),
                    });
                    let found = found.map(Rc::new);
                    self.nodes.borrow_mut().insert(node, found.clone());
                    found
                }
            }?;
            out.add(&found.changes);
            open.extend(found.next.iter().filter(|n| !seen.contains(*n)).cloned());
        }
        let mut seen = HashSet::new();
        out.values.retain(|w| seen.insert(w.clone()));
        (out.values.len() <= 200).then_some(out)
    }

    fn look(&self, check: impl FnOnce() -> bool) -> Option<Found> {
        let outer = self.found.take();
        let fine = check();
        let found = self.found.replace(outer);
        fine.then_some(found)
    }

    /// Something is written into the object that is followed; it starts at this
    /// token.
    fn write(&self, file: usize, t: &Tokens, i: usize, path: &[Key]) -> bool {
        let Some(token) = t.all().get(i) else {
            return false;
        };
        let value = Written {
            file,
            at: token.start,
            path: path.to_vec(),
        };
        self.found.borrow_mut().changes.values.push(value);
        true
    }

    fn moves(&self) {
        self.found.borrow_mut().changes.moved = true;
    }

    fn takes_out(&self) {
        self.found.borrow_mut().changes.less = true;
    }

    /// Whatever happens to the object under this name counts as well. `false` if
    /// that is known not to be followed.
    pub(super) fn harmless(&self, file: usize, name: &str, path: &[Key]) -> bool {
        self.next(file, name, false, path)
    }

    fn next(&self, file: usize, name: &str, result: bool, path: &[Key]) -> bool {
        if path.is_empty() {
            return true;
        }
        if path.len() > MAX_LEVELS {
            return false;
        }
        self.found.borrow_mut().next.push(Node {
            file,
            name: name.to_string(),
            result,
            path: path.to_vec(),
        });
        true
    }

    fn is_harmless(&self, file: usize, name: &str, path: &[Key]) -> bool {
        let (Some(known), Some(code)) = (self.meaning(file, name), self.code(file)) else {
            return false;
        };
        let t = self.tokens(file, &code);
        let own = known
            .used
            .iter()
            .all(|&i| self.follow(file, &t, i, i + 1, path));
        own && known.exported.iter().all(|e| self.others(file, e, path, 0))
            && (code.module || self.strangers(file, name).is_empty())
    }

    /// What a function gives, wherever it is called.
    fn results_harmless(&self, file: usize, name: &str, path: &[Key]) -> bool {
        let Some(sites) = self.sites(file, name) else {
            return false;
        };
        sites.iter().all(|site| {
            let Some(code) = self.code(site.file) else {
                return false;
            };
            let t = self.tokens(site.file, &code);
            match site.kind {
                SiteKind::Call(open) => {
                    let Some(open) = code.token_at(open) else {
                        return false;
                    };
                    let (Some(name), Some(close)) = (t.callee(open), code.close(open)) else {
                        return false;
                    };
                    let start = name - self.owner(&t, name);
                    self.follow(site.file, &t, start, close + 1, path)
                }
                SiteKind::Visit(from, to) => self.gathered(site.file, &t, from, to, path),
                _ => false,
            }
        })
    }

    /// What a function gives to the method of a list that ends at `to`.
    fn gathered(&self, file: usize, t: &Tokens, from: usize, to: usize, path: &[Key]) -> bool {
        match t.text(to + 2) {
            // It could be a list whose elements are taken.
            "flatMap" => false,
            "map" => {
                let open = to + 3;
                let close = t.file.close(open).filter(|_| t.text(open) == "(");
                close.is_some_and(|c| self.follow(file, t, from, c + 1, &under(Key::Any, path)))
            }
            // Only yes or no.
            _ => true,
        }
    }

    /// An object that a function gives, whose parameters start at this token.
    fn given_on(&self, file: usize, t: &Tokens, open: usize, path: &[Key]) -> bool {
        let code = t.file;
        if (1..=4).any(|n| matches!(t.before(open, n), "async" | "*")) {
            return false;
        }
        let mut function = (open.saturating_sub(2)..open).rev();
        let function = function.find(|i| t.text(*i) == "function");
        let first = function.unwrap_or(open);
        if let Some(call) = first.checked_sub(1).filter(|c| t.text(*c) == "(")
            && let (Some(name), Some(close)) = (t.callee(call), code.close(call))
            && KEEPS.contains(&t.text(name))
        {
            // `useMemo(() => table[x])`
            let start = name - self.owner(t, name);
            if ["computed", "useComputed"].contains(&t.text(name)) {
                return self.goes(file, t, start, close, &under(name_key("value"), path));
            }
            return self.goes(file, t, start, close, path);
        }
        match self.holder(file, t, open) {
            Some(Holder::Name(name)) => self.next(file, &name, true, path),
            Some(Holder::Default) => self.next(file, "default ", true, path),
            Some(Holder::List(from, to)) => self.gathered(file, t, from, to, path),
            Some(Holder::For(_)) => true, // on the page
            Some(Holder::Setter(name)) => {
                let known = self.meaning(file, &name);
                match known.as_ref().map(|k| &k.meanings[..]) {
                    Some([Meaning::Part { second, .. }]) => match second {
                        Second::None => true,
                        Second::Name(value) => self.harmless(file, value, path),
                        Second::Unknown => false,
                    },
                    _ => false,
                }
            }
            None => false,
        }
    }

    /// Where the parameters start of the function that has this `return`.
    fn function_around(&self, t: &Tokens, at: usize) -> Option<usize> {
        let mut inner = at;
        for _ in 0..40 {
            let block = t.file.around(inner)?;
            if t.text(block) != "{" {
                return None;
            }
            inner = block;
            match t.before(block, 1) {
                "=>" => return self.parameters_of(t, block - 1),
                "else" | "try" | "finally" | "do" | ";" | "{" | "}" => continue,
                ")" => {
                    let open = t.open_of(block - 1)?;
                    if t.before(open, 1) == "function" || t.before(open, 2) == "function" {
                        return Some(open);
                    }
                    let control = ["if", "for", "while", "switch", "catch"];
                    if !control.contains(&t.before(open, 1)) || t.before(open, 2) == "." {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        None
    }

    /// Before this arrow.
    fn parameters_of(&self, t: &Tokens, arrow: usize) -> Option<usize> {
        let last = arrow.checked_sub(1)?;
        match t.kind(last)? {
            Kind::Close => t.open_of(last),
            Kind::Word if t.before(last, 1) != ":" => Some(last),
            _ => None,
        }
    }

    /// Those that import a table.
    fn others(&self, file: usize, name: &str, path: &[Key], depth: usize) -> bool {
        let Some(links) = self.importers(file, name) else {
            return false;
        };
        if depth > 8 {
            return false;
        }
        let named = links.iter().all(|link| match &link.taken {
            Taken::Names(names) => names
                .iter()
                .filter(|n| n.0 == name)
                .all(|n| self.harmless(link.file, &n.1, path)),
            Taken::Passed(names) => names
                .iter()
                .filter(|n| n.0 == name)
                .all(|n| self.others(link.file, &n.1, path, depth + 1)),
            Taken::All => name == "default" || self.others(link.file, name, path, depth + 1),
            Taken::Space(space) => self.harmless(link.file, space, &under(name_key(name), path)),
            Taken::Later(_) => name != "default",
            Taken::Unknown => false,
        });
        // Some tools import names on their own.
        named
            && self
                .strangers(file, name)
                .iter()
                .all(|f| self.harmless(*f, name, path))
    }

    /// Files that use this name without saying where it is from.
    pub(super) fn strangers(&self, file: usize, name: &str) -> Vec<usize> {
        let mut out = Vec::new();
        for &f in self.with_word(name) {
            if f == file {
                continue;
            }
            match self.code(f) {
                Some(code) => {
                    let known = self.meaning(f, name);
                    let own = known.as_ref().is_some_and(|k| !k.meanings.is_empty());
                    let unused = known
                        .as_ref()
                        .is_some_and(|k| k.used.is_empty() && code.tags.is_empty());
                    if !own && !unused {
                        out.push(f);
                    }
                }
                None if self.may_run(f) => out.push(f),
                None => {}
            }
        }
        out
    }

    /// Are there objects in the project that stand for what is in `value`?
    fn has_refs(&self) -> bool {
        *self
            .refs
            .get_or_init(|| REFS.iter().any(|r| !self.with_word(r).is_empty()))
    }

    /// What is left of a path after a property is taken. Nothing if that is not
    /// where the string is. There can be two ways, because a property `value`
    /// may be written or not.
    fn taken<'p>(&self, key: &Key, path: &'p [Key]) -> [Option<&'p [Key]>; 2] {
        let Some((first, rest)) = path.split_first() else {
            // Of a string.
            return [Some(path), None];
        };
        match (key, first) {
            (Key::Name(a), Key::Name(b)) if a == b => [Some(rest), None],
            (Key::Name(a), _) if a == "value" && self.has_refs() => {
                [Some(path), (*first == Key::Any).then_some(rest)]
            }
            (_, Key::Name(b)) if b == "value" && self.has_refs() => {
                let [one, two] = self.taken(key, rest);
                match key {
                    Key::Any => [Some(rest), one],
                    _ => [one, two],
                }
            }
            (Key::Name(_), Key::Name(_)) => [None, None],
            _ => [Some(rest), None],
        }
    }

    /// An object that starts at a token; `at` is the token after what was read
    /// of it.
    pub(super) fn follow(
        &self,
        file: usize,
        t: &Tokens,
        start: usize,
        mut at: usize,
        path: &[Key],
    ) -> bool {
        let code = t.file;
        let mut path = path.to_vec();
        loop {
            // A function that somebody wants to know the calls of.
            let called = match (t.text(at), t.text(at + 1)) {
                ("(", _) => Some(at),
                ("?.", "(") => Some(at + 1),
                _ => None,
            };
            if path.len() == 1
                && is_function(&path)
                && let Some(open) = called
            {
                return self.write(file, t, open, &path);
            }
            if t.text(at) == "!" && matches!(t.text(at + 1), "." | "[") {
                at += 1;
            }
            let dot = matches!(t.text(at), "." | "?.");
            let open = if t.text(at) == "[" {
                Some(at)
            } else if t.text(at) == "?." && t.text(at + 1) == "[" {
                Some(at + 1)
            } else {
                None
            };
            let property = if let Some(open) = open {
                let same_line = !t.all()[open].line || t.text(at) == "?.";
                let Some(close) = code.close(open).filter(|_| same_line) else {
                    return false;
                };
                at = close + 1;
                match t.kind(open + 1) {
                    Some(Kind::Text | Kind::Number) if open + 2 == close => {
                        t.key(open + 1).unwrap_or(Key::Any)
                    }
                    _ => Key::Any,
                }
            } else if dot && t.text(at + 2) == "(" && path.len() == 2 && is_function(&path) {
                at += 2;
                name_key(t.text(at - 1))
            } else if dot && t.text(at + 2) == "(" {
                // `table.name()`, where the function itself is what matters.
                if path.is_empty() || path == [name_key(t.text(at + 1))] {
                    return true;
                }
                let Some(close) = code.close(at + 2) else {
                    return false;
                };
                let args = (at + 2, close);
                match self.method(file, t, t.text(at + 1), args, &path) {
                    Ok(longer) => path = longer,
                    Err(fine) => return fine,
                }
                at = close + 1;
                continue;
            } else if dot && t.text(at + 1) == "length" && self.is_length(t) {
                if t.text(at + 2) == "=" {
                    self.takes_out();
                }
                return true;
            } else if dot && t.kind(at + 1) == Some(Kind::Word) {
                at += 2;
                name_key(t.text(at - 1))
            } else if at == start + 1 && t.text(at) == "(" && !t.all()[at].line {
                // The value of a signal.
                let Some(close) = code.close(at) else {
                    return false;
                };
                at = close + 1;
                if path.first() == Some(&name_key("value")) {
                    path.remove(0);
                }
                continue;
            } else {
                return self.goes(file, t, start, at - 1, &path);
            };
            let [one, two] = self.taken(&property, &path);
            if let Some(two) = two
                && !self.follow(file, t, start, at, two)
            {
                return false;
            }
            match one {
                Some(rest) => path = rest.to_vec(),
                None => return true,
            }
        }
    }

    /// A method of a list: where the string is in what it gives, or whether that
    /// is the end of it and all is well.
    fn method(
        &self,
        file: usize,
        t: &Tokens,
        name: &str,
        args: (usize, usize),
        path: &[Key],
    ) -> Result<Vec<Key>, bool> {
        let rest = &path[1..];
        let visits = |places: &[usize]| self.visits(file, t, args, rest, places);
        let added = |from: usize| self.added(file, t, args, from, path);
        let fine = |fine: bool, path: Vec<Key>| if fine { Ok(path) } else { Err(false) };
        match name {
            "includes" | "indexOf" | "lastIndexOf" | "join" | "keys" | "hasOwnProperty" => {
                Err(true)
            }
            "at" => Ok(rest.to_vec()),
            "pop" => {
                self.takes_out();
                Ok(rest.to_vec())
            }
            "shift" => {
                self.moves();
                Ok(rest.to_vec())
            }
            "find" | "findLast" => fine(visits(&[0]), rest.to_vec()),
            "filter" => fine(visits(&[0]), somewhere(path)),
            "slice" | "toReversed" => Ok(somewhere(path)),
            "toSorted" => fine(visits(&[0, 1]), somewhere(path)),
            "reverse" => {
                self.moves();
                Ok(somewhere(path))
            }
            "sort" => {
                self.moves();
                fine(visits(&[0, 1]), somewhere(path))
            }
            "push" => Err(added(0)),
            "unshift" => {
                self.moves();
                Err(added(0))
            }
            "splice" => {
                self.moves();
                fine(added(2), somewhere(path))
            }
            "map" | "flatMap" | "some" | "every" | "forEach" | "findIndex" => Err(visits(&[0])),
            // The first is what it gave before, or what it starts with.
            "reduce" | "reduceRight" => {
                let starts = self.arguments_at(t, args.0, args.1).len() > 1;
                Err(visits(if starts { &[1] } else { &[0, 1] }))
            }
            _ => Err(false),
        }
    }

    /// Elements that a method puts into a list, from one of its arguments on.
    fn added(
        &self,
        file: usize,
        t: &Tokens,
        args: (usize, usize),
        from: usize,
        path: &[Key],
    ) -> bool {
        let (open, close) = args;
        self.arguments_at(t, open, close)
            .into_iter()
            .skip(from)
            .all(|i| match t.text(i) {
                "..." => self.write(file, t, i + 1, &somewhere(path)),
                _ => self.write(file, t, i, &path[1..]),
            })
    }

    /// The first tokens of the arguments in these parentheses.
    fn arguments_at(&self, t: &Tokens, open: usize, close: usize) -> Vec<usize> {
        let own = |i: &usize| t.file.around(*i) == Some(open);
        let commas = (open + 1..close).filter(|i| t.text(*i) == "," && own(i));
        let starts = std::iter::once(open).chain(commas);
        starts.map(|i| i + 1).filter(|i| *i < close).collect()
    }

    /// Is `length` always the length of a list here, not a name in an object?
    fn is_length(&self, t: &Tokens) -> bool {
        let words = t.file.words("length").iter();
        let mut tokens = words.filter_map(|at| t.file.token_at(*at));
        tokens.all(|i| matches!(t.before(i, 1), "." | "?."))
    }

    /// A function that gets the elements of a list in these places, in a call with
    /// these parentheses.
    fn visits(
        &self,
        file: usize,
        t: &Tokens,
        args: (usize, usize),
        path: &[Key],
        places: &[usize],
    ) -> bool {
        let (open, close) = args;
        let first = open + 1;
        if first == close {
            return true;
        }
        let all = |f: usize, at: usize| {
            let one = |place: &usize| self.parameter_harmless(f, at, *place, path);
            self.few_parameters(f, at) && places.iter().all(one)
        };
        let one = t.text(first + 1);
        if t.kind(first) == Some(Kind::Word) && matches!(one, ")" | ",") {
            if ["Boolean", "String", "Number"].contains(&t.text(first)) {
                return true;
            }
            return match self.taker(file, t.text(first), 0) {
                Some(Taker::Function(f, at)) => all(f, at),
                _ => false,
            };
        }
        self.function_at(file, t, first)
            .is_some_and(|at| all(file, at))
    }

    /// A third one would be the list itself.
    fn few_parameters(&self, file: usize, at: usize) -> bool {
        let Some(code) = self.code(file) else {
            return false;
        };
        let t = self.tokens(file, &code);
        let Some(open) = code.token_at(at) else {
            return false;
        };
        let Some(close) = code.close(open) else {
            return t.kind(open) == Some(Kind::Word);
        };
        let inner = (open + 1..close).filter(|i| code.around(*i) == Some(open));
        let commas = inner.filter(|i| t.text(*i) == ",").count();
        // `arguments` has all of them.
        commas < 2 && code.words("arguments").is_empty()
    }

    /// Where the parameters start of the function whose first token this is.
    pub(super) fn function_at(&self, file: usize, t: &Tokens, first: usize) -> Option<usize> {
        let mut i = first;
        if t.text(i) == "async" {
            i += 1;
        }
        if t.text(i) == "function" {
            let open = (i + 1..i + 3).find(|k| t.text(*k) == "(")?;
            return Some(t.all()[open].start);
        }
        if t.text(i) == "(" {
            let close = t.file.close(i)?;
            if t.text(close + 1) == "=>" || (t.text(close + 1) == ":" && t.parameters(i)) {
                return Some(t.all()[i].start);
            }
            return None;
        }
        if t.kind(i)? != Kind::Word {
            return None;
        }
        if t.text(i + 1) == "=>" {
            return Some(t.all()[i].start);
        }
        // `memo(…)`, `React.forwardRef<A, B>(…)`
        if t.text(i) == "React" && t.text(i + 1) == "." {
            i += 2;
        }
        if !super::WRAPS.contains(&t.text(i)) {
            return None;
        }
        let open = match t.text(i + 1) {
            "<" => t.after_generics(i + 1)?,
            _ => i + 1,
        };
        if t.text(open) != "(" {
            return None;
        }
        let one = t.kind(open + 1) == Some(Kind::Word) && matches!(t.text(open + 2), ")" | ",");
        if one {
            return match self.taker(file, t.text(open + 1), 0)? {
                Taker::Function(f, at) if f == file => Some(at),
                _ => None,
            };
        }
        self.function_at(file, t, open + 1)
    }

    /// The one function that a name stands for.
    pub(super) fn taker(&self, file: usize, name: &str, depth: usize) -> Option<Taker> {
        if depth > 8 {
            return None;
        }
        let known = self.meaning(file, name)?;
        let [meaning] = &known.meanings[..] else {
            return None;
        };
        self.meant(file, meaning, depth)
    }

    fn meant(&self, file: usize, meaning: &Meaning, depth: usize) -> Option<Taker> {
        match meaning {
            Meaning::Function(at) => Some(Taker::Function(file, *at)),
            Meaning::Value(at) => {
                let code = self.code(file)?;
                let t = self.tokens(file, &code);
                let first = code.token_at(*at)?;
                self.function_at(file, &t, first)
                    .map(|at| Taker::Function(file, at))
            }
            // `const { name } = a`, where all of `a` is imported.
            Meaning::Part { whole, steps, .. } => {
                let (Meaning::Value(at), [Step::Key(Key::Name(name), None)]) =
                    (&**whole, &steps[..])
                else {
                    return None;
                };
                let [one] = &self.expression(file, *at)?[..] else {
                    return None;
                };
                let known = self.meaning(file, self.text(file, one))?;
                match &known.meanings[..] {
                    [Meaning::Import { name: all, from }] if all == "*" => {
                        let import = Meaning::Import {
                            name: name.clone(),
                            from: from.clone(),
                        };
                        self.meant(file, &import, depth + 1)
                    }
                    _ => None,
                }
            }
            Meaning::Import { name, from } => {
                let [to] = self.targets(file, from)[..] else {
                    return None;
                };
                match self.exported(to, name, 0)? {
                    (to, Export::Name(name)) => self.taker(to, &name, depth + 1),
                    (to, Export::Value(at)) => {
                        let code = self.code(to)?;
                        let t = self.tokens(to, &code);
                        self.function_at(to, &t, code.token_at(at)?)
                            .map(|at| Taker::Function(to, at))
                    }
                    (to, Export::Component) => Some(Taker::Component(to)),
                }
            }
            _ => None,
        }
    }

    /// What does a function do with what it is given in one place?
    fn parameter_harmless(&self, file: usize, at: usize, place: usize, path: &[Key]) -> bool {
        if path.is_empty() {
            return true;
        }
        let Some(code) = self.code(file) else {
            return false;
        };
        let t = self.tokens(file, &code);
        let Some(open) = code.token_at(at) else {
            return false;
        };
        if !code.words("arguments").is_empty() {
            return false;
        }
        let from = match t.text(open) {
            "(" => {
                let Some(close) = code.close(open) else {
                    return false;
                };
                let commas: Vec<usize> = (open + 1..close)
                    .filter(|i| code.around(*i) == Some(open) && t.text(*i) == ",")
                    .collect();
                if (open + 1..close).any(|i| code.around(i) == Some(open) && t.text(i) == "...") {
                    return false;
                }
                match place {
                    0 => open + 1,
                    n if n <= commas.len() => commas[n - 1] + 1,
                    _ => return true, // not taken
                }
            }
            _ if place == 0 => open,
            _ => return true,
        };
        self.names_harmless(file, &t, from, path)
    }

    /// The names that a pattern or a single name gives to an object.
    fn names_harmless(&self, file: usize, t: &Tokens, from: usize, path: &[Key]) -> bool {
        if t.text(from) == ")" || path.is_empty() {
            return true;
        }
        if t.kind(from) == Some(Kind::Word) {
            return self.harmless(file, t.text(from), path);
        }
        let Some(close) = t.file.close(from) else {
            return false;
        };
        (from + 1..close)
            .filter(|i| t.kind(*i) == Some(Kind::Word))
            .all(|i| match t.role(i) {
                Role::Declared {
                    meaning: Meaning::Part { steps, .. },
                    ..
                } => {
                    let mut paths = vec![path];
                    for step in &steps {
                        let next = paths.iter().flat_map(|path| match step {
                            Step::Key(key, _) => self.taken(key, path),
                            Step::Rest(names) => {
                                let other =
                                    |k: &Key| matches!(k, Key::Name(n) if names.contains(n));
                                [Some(*path).filter(|p| !p.first().is_some_and(other)), None]
                            }
                        });
                        paths = next.flatten().collect();
                    }
                    paths.iter().all(|p| self.harmless(file, t.text(i), p))
                }
                Role::Other | Role::Used => true,
                _ => false,
            })
    }

    /// What does a component do with its properties?
    fn properties_harmless(&self, file: usize, path: &[Key]) -> bool {
        let Some(Key::Name(attr)) = path.first() else {
            return false;
        };
        let Some(code) = self.code(file) else {
            return false;
        };
        let t = self.tokens(file, &code);
        if code.language == Language::Vue || code.language == Language::Svelte {
            // Known by its own name.
            let used = self
                .meaning(file, attr)
                .is_some_and(|k| k.meanings.is_empty() || self.harmless(file, attr, &path[1..]));
            if !used {
                return false;
            }
        }
        let makers = match code.language {
            Language::Vue => ["defineProps", "$props", "withDefaults"],
            Language::Svelte => ["$props", "$$props", "$$restProps"],
            _ => ["Astro", "", ""],
        };
        let places = makers.iter().filter(|m| !m.is_empty());
        places.flat_map(|m| code.words(m)).all(|&at| {
            let Some(i) = code.token_at(at) else {
                return code.language != Language::Astro || code.region(at).is_none();
            };
            let end = match (t.text(i), t.text(i + 1)) {
                ("Astro", ".") if t.text(i + 2) == "props" => i + 2,
                ("Astro", _) => return true,
                (_, "(") => match code.close(i + 1) {
                    Some(c) => c,
                    None => return false,
                },
                (_, "<") => match t.after_generics(i + 1).and_then(|o| code.close(o)) {
                    Some(c) => c,
                    None => return false,
                },
                _ => i,
            };
            // `withDefaults(defineProps(), {})`
            if t.before(i, 1) == "(" && t.before(i, 2) == "withDefaults" {
                return true;
            }
            match t.before(i, 1) {
                "=" => match t.text(i.saturating_sub(2)) {
                    "}" => t
                        .open_of(i - 2)
                        .is_some_and(|o| self.names_harmless(file, &t, o, path)),
                    _ if t.kind(i - 2) == Some(Kind::Word) => {
                        self.harmless(file, t.text(i - 2), path)
                    }
                    _ => false,
                },
                _ => self.follow(file, &t, i, end + 1, path),
            }
        })
    }

    /// Where an expression goes, from its first to its last token.
    fn goes(&self, file: usize, t: &Tokens, s: usize, e: usize, path: &[Key]) -> bool {
        let (before, after) = (t.before(s, 1), t.text(e + 1));
        let code = t.file;
        let region = code.region(t.all()[s].start).copied();
        if after.ends_with('=') && !compares(after) {
            // Another value for the variable, or something new in the object.
            if s == e {
                return true;
            }
            // In a pattern it is what the pattern is given.
            let pattern = code
                .around(s)
                .is_some_and(|o| t.text(o) != "(" && t.pattern(o));
            return matches!(after, "=" | "||=" | "&&=" | "??=")
                && !pattern
                && self.write(file, t, e + 2, path);
        }
        if matches!(after, "++" | "--") || matches!(before, "++" | "--") {
            return s == e;
        }
        if before == "delete" {
            self.takes_out();
            return true;
        }
        if path.is_empty()
            || compares(after)
            || matches!(
                before,
                "==" | "===" | "!=" | "!==" | "!" | "typeof" | "in" | "instanceof"
            )
            || matches!(after, "in" | "instanceof" | "?" | "&&")
        {
            return true;
        }
        let around = code.around(s);
        // What declares names in a template.
        let roots = |file: usize| {
            let from = code.tokens.partition_point(|x| x.start < t.all()[s].start);
            let region = region?;
            let names = (from.saturating_sub(40)..from + 200).filter_map(|i| {
                let at = code.tokens.get(i)?.start;
                let root = code.roots.get(&i)?;
                (region.span.start <= at && at < region.span.end).then_some((i, *root))
            });
            let names: Vec<(usize, Root)> = names.collect();
            Some(names.into_iter().all(|(i, root)| match root {
                Root::Each(_) => {
                    let own = self.taken(&Key::Any, path);
                    let mut own = own.into_iter().flatten();
                    own.all(|p| self.names_harmless(file, t, i, p))
                }
                Root::Value(_) => self.names_harmless(file, t, i, path),
                Root::Index(_) => true,
                Root::Unknown => false,
            }))
        };
        if let Some(r) = region
            && around.is_none()
            && r.template
            && matches!(r.head, Head::Each | Head::For | Head::Constant)
        {
            return roots(file).unwrap_or(false);
        }
        match before {
            "..." if around.is_none() => {
                // `<Button {...props}>` in Svelte and Astro
                let tag = region.and_then(|r| r.attr).map(|(_, tag)| code.tags[tag]);
                return tag.is_some_and(|tag| {
                    let tag = tag.name.of(t.src);
                    match is_native(tag) {
                        true => !is_function(path),
                        false => self.given_in(file, tag, path),
                    }
                });
            }
            "..." => {
                // The same objects in another one.
                let Some((open, close)) = around.and_then(|o| Some((o, code.close(o)?))) else {
                    return false;
                };
                return match t.text(open) {
                    "[" if !self.index(t, open) && !t.pattern(open) => {
                        path.len() <= 1 || self.follow(file, t, open, close + 1, &somewhere(path))
                    }
                    "{" if self.object_at(t, open) && !t.in_tag(open - 1) => {
                        path.len() <= 1 || self.follow(file, t, open, close + 1, path)
                    }
                    "(" => {
                        // Each of them on its own.
                        let list = t.before(open, 2) == "." && t.before(open, 1) == "push";
                        path.len() <= 1 || (list && self.pushed(file, t, open, &path[1..]))
                    }
                    _ => match self.markup_tag(t, open) {
                        Some(tag) => self.given_to_tag(file, t, tag, path),
                        None => false,
                    },
                };
            }
            "of" => {
                let rest = &path[1..];
                return match s.checked_sub(2) {
                    _ if rest.is_empty() => true,
                    Some(k) if t.kind(k) == Some(Kind::Word) => {
                        self.harmless(file, t.text(k), rest)
                    }
                    Some(k) => t
                        .open_of(k)
                        .is_some_and(|o| self.names_harmless(file, t, o, rest)),
                    None => false,
                };
            }
            // Text.
            "${" => return true,
            _ => {}
        }
        let either = |op: &str| matches!(op, "||" | "??");
        let choice =
            matches!(before, "?" | "&&") || either(before) || either(after) || after == ":";
        if choice || (before == ":" && self.ternary(t, s)) {
            // All of the expression.
            let mut from = s;
            while let Some(p) = from.checked_sub(1) {
                if Some(p) == around
                    || (code.around(p) == around
                        && matches!(
                            t.text(p),
                            "=" | "," | ";" | "return" | "=>" | "const" | "let" | ""
                        )
                        && t.kind(p) != Some(Kind::Text)
                        && t.kind(p) != Some(Kind::Close))
                    || s - p > 500
                {
                    break;
                }
                if t.text(p) == ":" && code.around(p) == around && !self.ternary(t, p + 1) {
                    break;
                }
                from = p;
            }
            let limit = around
                .and_then(|o| code.close(o))
                .unwrap_or(code.tokens.len());
            let to = (e + 1..limit)
                .find(|i| code.around(*i) == around && matches!(t.text(*i), "," | ";"))
                .unwrap_or(limit);
            return self.arrives(file, t, from, to - 1, path);
        }
        self.arrives(file, t, s, e, path)
    }

    /// The calls of a function that is written at these tokens.
    pub(super) fn calls_of(
        &self,
        file: usize,
        t: &Tokens,
        first: usize,
        last: usize,
    ) -> Option<Changes> {
        let path = [name_key(CALLED)];
        self.changes_by(&path, |path| self.arrives(file, t, first, last, path))
    }

    /// The same for all of an expression.
    fn arrives(&self, file: usize, t: &Tokens, s: usize, e: usize, path: &[Key]) -> bool {
        let code = t.file;
        let before = t.before(s, 1);
        let region = code.region(t.all()[s].start).copied();
        let around = code.around(s);
        let end = |i: usize| around.and_then(|o| code.close(o)) == Some(i);
        match before {
            "=" => {
                let Some(k) = s.checked_sub(2) else {
                    return false;
                };
                if t.kind(k) == Some(Kind::Close)
                    && let Some(open) = t.open_of(k)
                    && matches!(t.before(open, 1), "const" | "let" | "var")
                {
                    return self.names_harmless(file, t, open, path);
                }
                if t.kind(k) == Some(Kind::Word)
                    && matches!(t.role(k), Role::Declared { .. } | Role::Assigned(_))
                {
                    return self.harmless(file, t.text(k), path);
                }
                // `const a: Type = b`
                let typed = (s.saturating_sub(60)..s).rev().find(|i| {
                    code.around(*i) == around && matches!(t.text(*i), "const" | "let" | "var" | ";")
                });
                typed.is_some_and(|i| {
                    let own = matches!(t.role(i + 1), Role::Declared {
                        meaning: Meaning::Value(at), ..
                    } if at == t.all()[s].start);
                    t.text(i) != ";" && own && self.harmless(file, t.text(i + 1), path)
                })
            }
            "(" if end(e + 1) => {
                let open = s - 1;
                let called = open.checked_sub(1).is_some_and(|c| {
                    matches!(t.kind(c), Some(Kind::Word | Kind::Close)) || t.text(c) == ">"
                });
                let control = ["return", "in", "of", "case", "typeof"];
                if !called || control.contains(&t.before(open, 1)) {
                    return self.follow(file, t, open, e + 2, path);
                }
                self.argument(file, t, open, 0, path)
            }
            "(" => self.argument(file, t, s - 1, 0, path),
            "=>" => self
                .parameters_of(t, s - 1)
                .is_some_and(|open| self.given_on(file, t, open, path)),
            "return" => self
                .function_around(t, s - 1)
                .is_some_and(|open| self.given_on(file, t, open, path)),
            _ if self.statement(t, s, e) => true,
            "{" | "," | "[" | ":" => {
                let Some(open) = around else {
                    return false;
                };
                let Some(close) = code.close(open) else {
                    return false;
                };
                match t.text(open) {
                    "(" if before == "," => {
                        let commas = (open + 1..s)
                            .filter(|i| code.around(*i) == around && t.text(*i) == ",");
                        self.argument(file, t, open, commas.count(), path)
                    }
                    "[" if self.index(t, open) => true,
                    "[" if t.pattern(open) => false,
                    "[" => {
                        let mut own = (open + 1..s).filter(|i| code.around(*i) == around);
                        let place = match own.clone().any(|i| t.text(i) == "...") {
                            true => Key::Any,
                            false => {
                                let commas = own.by_ref().filter(|i| t.text(*i) == ",");
                                name_key(&commas.count().to_string())
                            }
                        };
                        self.follow(file, t, open, close + 1, &under(place, path))
                    }
                    "{" if before == "{" && t.before(open, 1) == "=" && t.in_tag(open - 1) => {
                        let attr = t.text(open - 2);
                        let hyphen = t.before(open, 3) == "-";
                        let tag = t.tag_of(open - 1);
                        end(e + 1)
                            && !hyphen
                            && tag.is_some_and(|k| self.attribute_harmless(file, t, k, attr, path))
                    }
                    "{" if before == "{"
                        && end(e + 1)
                        && t.before(open, 1) == ">"
                        && !is_function(path) =>
                    {
                        // `<b>{name}</b>`
                        self.markup_tag(t, open - 1).is_some_and(|k| native(t, k))
                    }
                    "{" if t.pattern(open) => false,
                    "{" => {
                        let key = match before {
                            ":" if t.before(s, 2) == "]" => Key::Any,
                            ":" => match s.checked_sub(2).and_then(|k| t.key(k)) {
                                Some(key) => key,
                                None => return false,
                            },
                            // `{ name }`
                            _ if s == e => name_key(t.text(s)),
                            _ => return false,
                        };
                        self.object_at(t, open)
                            && self.follow(file, t, open, close + 1, &under(key, path))
                    }
                    _ => false,
                }
            }
            "" if region.is_some_and(|r| r.template) && around.is_none() => {
                let region = region.unwrap();
                let Some((name, tag)) = region.attr else {
                    return !is_function(path); // text on the page
                };
                let whole = t
                    .all()
                    .get(e + 1)
                    .is_none_or(|x| x.end > region.span.end || x.start == x.end);
                let name = name.of(t.src);
                let tag = code.tags[tag];
                if is_native(tag.name.of(t.src))
                    || (name.starts_with("v-") && !name.starts_with("v-bind"))
                {
                    return whole;
                }
                let tag = tag.name.of(t.src);
                if name == "v-bind" {
                    // All of its properties.
                    return whole && (path.len() <= 1 || self.given_in(file, tag, path));
                }
                let name = match name {
                    // `<Button {tone}>`
                    "" if s == e => t.text(s),
                    "" => return false,
                    _ => name.trim_start_matches("v-bind").trim_start_matches(':'),
                };
                let name = name.split('.').next().unwrap_or(name);
                if matches!(name, "class" | "style" | "key" | "is" | "ref") {
                    return whole;
                }
                whole && self.given_in(file, tag, &under(name_key(&camel(name)), path))
            }
            _ => false,
        }
    }

    /// Properties for a component in a template.
    fn given_in(&self, file: usize, tag: &str, path: &[Key]) -> bool {
        match self.taker(file, &self.imported_as(file, tag), 0) {
            Some(Taker::Component(f)) => self.properties_harmless(f, path),
            Some(Taker::Function(f, at)) => self.parameter_harmless(f, at, 0, path),
            None => false,
        }
    }

    /// `list.push(...others)`: their elements are in both.
    fn pushed(&self, file: usize, t: &Tokens, open: usize, path: &[Key]) -> bool {
        let Some(name) = open.checked_sub(3) else {
            return false;
        };
        t.kind(name) == Some(Kind::Word)
            && !matches!(t.before(name, 1), "." | "?.")
            && self.harmless(file, t.text(name), &under(Key::Any, path))
    }

    /// `React.` before a name.
    fn owner(&self, t: &Tokens, name: usize) -> usize {
        if t.before(name, 1) == "." { 2 } else { 0 }
    }

    /// Does this bracket hold the name of a property?
    fn index(&self, t: &Tokens, open: usize) -> bool {
        open > 0
            && matches!(t.kind(open - 1), Some(Kind::Word | Kind::Close))
            && !matches!(t.before(open, 1), "return" | "of" | "in")
    }

    /// Is this the brace of an object, not of a block?
    fn object_at(&self, t: &Tokens, open: usize) -> bool {
        let before = t.before(open, 1);
        let ends = [
            "=", "(", ",", ":", "[", "return", "?", "||", "??", "&&", "...",
        ];
        // `:class="{ … }"`
        let region = t.file.region(t.all()[open].start);
        let alone = region.is_some_and(|r| r.template && r.attr.is_some())
            && t.file.around(open).is_none()
            && open > 0
            && t.all()[open - 1].start == t.all()[open - 1].end;
        ends.contains(&before) || alone
    }

    /// The name of the tag in JSX that this token is in or ends.
    fn markup_tag(&self, t: &Tokens, i: usize) -> Option<usize> {
        let tag = t.tag_of(i)?;
        (t.all()[tag - 1].end == t.all()[tag].start).then_some(tag)
    }

    /// Something that is done, with a value that nobody takes.
    fn statement(&self, t: &Tokens, s: usize, e: usize) -> bool {
        // `{ name }` can be an object.
        if s == e || t.kind(s.wrapping_sub(1)) == Some(Kind::Text) {
            return false;
        }
        let ends = matches!(t.text(e + 1), ";" | "}") || t.all().get(e + 1).is_none_or(|t| t.line);
        let block = |open: usize| matches!(t.before(open, 1), ")" | "=>" | "else" | "try");
        let starts = match t.before(s, 1) {
            ";" | "}" | "else" => true,
            "{" => block(s - 1),
            ")" => {
                let open = t.open_of(s - 1);
                t.all()[s].line
                    || open.is_some_and(|o| matches!(t.before(o, 1), "if" | "for" | "while"))
            }
            "" => s == 0,
            _ => false,
        };
        ends && starts
    }

    /// Is the `:` before this token that of `a ? b : c`?
    fn ternary(&self, t: &Tokens, i: usize) -> bool {
        let around = t.file.around(i);
        let mut inner = 0;
        for k in (0..i - 1).rev().take(500) {
            if Some(k) == around {
                return false;
            }
            if t.file.around(k) != around {
                continue;
            }
            match t.text(k) {
                ":" => inner += 1,
                "?" if inner == 0 => return true,
                "?" => inner -= 1,
                "," | ";" | "=" | "=>" => return false,
                _ => {}
            }
        }
        false
    }

    /// An object given to a function.
    fn argument(&self, file: usize, t: &Tokens, open: usize, place: usize, path: &[Key]) -> bool {
        let Some(name) = t.callee(open) else {
            return false;
        };
        let Some(close) = t.file.close(open) else {
            return false;
        };
        let text = t.text(name);
        let object = t.before(name, 1) == ".";
        let start = name - self.owner(t, name);
        let given = |path: &[Key]| self.follow(file, t, start, close + 1, path);
        let copied = path.len() <= 1;
        if object {
            return match (t.before(name, 2), text) {
                ("Object", "keys") | ("console", _) | ("JSON", "stringify") => true,
                ("Object", "assign") if place == 0 => {
                    let mut more = self.arguments_at(t, open, close).into_iter().skip(1);
                    more.all(|i| t.text(i) != "..." && self.write(file, t, i, path)) && given(path)
                }
                ("Object", "assign") if copied => true,
                ("Object", "assign") => {
                    // Copied into the first one.
                    let first = open + 1;
                    let own = match t.kind(first) {
                        Some(Kind::Open) => t.text(first) == "{",
                        Some(Kind::Word) => {
                            t.text(first + 1) == "," && self.harmless(file, t.text(first), path)
                        }
                        _ => false,
                    };
                    own && given(path)
                }
                ("Object", "freeze") => copied || given(path),
                ("Object", "values") => given(&somewhere(path)),
                ("Array", "from") => copied || given(path),
                ("Object", "entries") => given(&under(Key::Any, &under(name_key("1"), &path[1..]))),
                ("React", hook) if hook.starts_with("use") && place > 0 => true,
                // `list.push(object)`: it is in both.
                (list, "push") if t.kind(name - 2) == Some(Kind::Word) => {
                    !matches!(t.before(name, 3), "." | "?.")
                        && self.harmless(file, list, &under(Key::Any, path))
                }
                (_, "includes" | "indexOf" | "lastIndexOf") => true,
                _ => false,
            };
        }
        // The helper, or `clsx`.
        if text == "classes" || self.joins(file, text) {
            return true;
        }
        let known = self.meaning(file, text);
        let own = known.is_none_or(|k| {
            let import =
                |m: &Meaning| matches!(m, Meaning::Import { from, .. } if !from.starts_with('.'));
            !(k.meanings.is_empty() || k.meanings.iter().all(import))
        });
        if !own {
            let hook = text.starts_with("use") || text == "watch" || text.starts_with("create");
            if hook && place > 0 {
                return true; // what it depends on
            }
            match text {
                "String" | "Boolean" | "Number" => return true,
                "splitProps" => return given(&under(Key::Any, path)),
                "toRefs" => {
                    let value = under(name_key("value"), &path[1..]);
                    return given(&under(path[0].clone(), &value));
                }
                "useState" | "createSignal" => return given(&under(name_key("0"), path)),
                "ref" | "shallowRef" | "useSignal" => {
                    return given(&under(name_key("value"), path));
                }
                "signal" => {
                    return given(&under(name_key("0"), path))
                        && given(&under(name_key("value"), path));
                }
                "unref" | "toValue" if path[0] == name_key("value") => {
                    return given(&path[1..]);
                }
                _ if text == "mergeProps" || super::SAME.contains(&text) => return given(path),
                _ => {}
            }
        }
        match self.taker(file, text, 0) {
            Some(Taker::Function(f, at)) => self.parameter_harmless(f, at, place, path),
            _ => false,
        }
    }

    /// An object given to a tag in JSX, whose name is at this token.
    fn attribute_harmless(
        &self,
        file: usize,
        t: &Tokens,
        tag: usize,
        attr: &str,
        path: &[Key],
    ) -> bool {
        // Solid's list.
        if t.text(tag) == "For"
            && attr == "each"
            && self.meaning(file, "For").is_some_and(|k| self.outside(&k))
        {
            // The first token of the function in it.
            let own = t.file.around(tag);
            let close = (tag..tag + 500).find(|i| t.text(*i) == ">" && t.file.around(*i) == own);
            let first = close.filter(|c| t.text(c + 1) == "{").map(|c| c + 2);
            let at = first.and_then(|f| self.function_at(file, t, f));
            return at.is_some_and(|at| {
                self.few_parameters(file, at) && self.parameter_harmless(file, at, 0, &path[1..])
            });
        }
        attr == "key" || self.given_to_tag(file, t, tag, &under(name_key(attr), path))
    }

    /// Properties for a tag in JSX.
    fn given_to_tag(&self, file: usize, t: &Tokens, tag: usize, path: &[Key]) -> bool {
        if t.text(tag + 1) == "." {
            return false;
        }
        match native(t, tag) {
            true => !is_function(path), // called with an event
            false => self.given_in(file, t.text(tag), path),
        }
    }
}

/// Is this the name of an element, not of a component?
fn native(t: &Tokens, tag: usize) -> bool {
    is_native(t.text(tag)) && t.text(tag + 1) != "."
}

fn is_native(tag: &str) -> bool {
    tag.bytes()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// `my-name` is `myName`.
pub(super) fn camel(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut up = false;
    for c in name.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}
