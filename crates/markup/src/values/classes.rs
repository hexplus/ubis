//! The classes of an element, and when each is there. From an expression such
//! as `clsx("a", on && "b", { c: !on })` this knows that `a` always comes with
//! `b`, and `c` never. It looks at one expression and follows no names.

use super::lexer::{Kind, Token, close, expression, top};
use crate::scan::Element;
use ubis_syntax::Span;

/// Something that has to be true, or not, for a class to be there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guard {
    /// The condition as it is written, with single spaces. Two of them with
    /// the same text agree.
    pub subject: String,
    /// It is compared with this.
    pub equals: Option<String>,
    pub on: bool,
}

#[derive(Clone, Debug)]
pub struct Class {
    pub name: String,
    pub span: Span,
    /// All of these have to hold.
    pub when: Vec<Guard>,
}

#[derive(Clone, Debug, Default)]
pub struct List {
    pub classes: Vec<Class>,
    /// There may be others.
    pub open: bool,
    /// A function may leave some of these out, as `twMerge` does.
    pub merged: bool,
}

impl Class {
    /// Never on the element at once.
    pub fn excludes(&self, other: &Class) -> bool {
        let clash = |a: &Guard, b: &Guard| {
            a.subject == b.subject
                && if a.equals == b.equals {
                    a.on != b.on
                } else {
                    a.on && b.on && a.equals.is_some() && b.equals.is_some()
                }
        };
        self.when
            .iter()
            .any(|a| other.when.iter().any(|b| clash(a, b)))
    }

    /// Wherever `other` is, this one is too.
    pub fn accompanies(&self, other: &Class) -> bool {
        self.when.iter().all(|g| other.when.contains(g))
    }

    /// The conditions in words, for a message.
    pub fn conditions(&self) -> String {
        let one = |g: &Guard| match (&g.equals, g.on) {
            (Some(v), true) => format!("{} is {v}", g.subject),
            (Some(v), false) => format!("{} is not {v}", g.subject),
            (None, true) => g.subject.clone(),
            (None, false) => format!("not {}", g.subject),
        };
        self.when.iter().map(one).collect::<Vec<_>>().join(", ")
    }
}

/// Functions that join their arguments, as strings, lists and objects.
const JOIN: [&str; 7] = [
    "clsx",
    "classnames",
    "classNames",
    "cx",
    "cc",
    "twJoin",
    "cn",
];
/// Those that then may drop classes which clash. `cn` often does.
const MERGE: [&str; 3] = ["twMerge", "cn", "extendTailwindMerge"];

/// Expressions nest at most so deep, and give at most so many classes.
const MAX_DEPTH: usize = 24;
const MAX_CLASSES: usize = 400;

/// What the element says about its classes. `expressions` says whether braces
/// in a string are an expression, as in Svelte, and not another language.
pub fn classes(src: &str, e: &Element, expressions: bool) -> List {
    let mut r = Reader {
        src,
        out: List {
            open: e.unread || !e.spreads.is_empty(),
            ..List::default()
        },
    };
    for (name, span) in &e.classes {
        r.class(name, *span, &[]);
    }
    for (name, span) in &e.toggled {
        // `class:name` is short for `class:name={name}`.
        let rest = &src[span.end..];
        let value = rest.strip_prefix("={").map(|_| span.end + 2);
        let guard = match value {
            Some(at) => expression(src, at).and_then(|t| r.guard(&t, true)),
            None => Some(vec![Guard {
                subject: name.clone(),
                equals: None,
                on: true,
            }]),
        };
        r.class(name, *span, &guard.unwrap_or_else(|| unique(*span)));
    }
    for (span, lists) in &e.bound {
        let inside = &src[..span.end];
        match expression(inside, span.start) {
            Some(t) if t.last().is_some_and(|l| inside[l.end..].trim().is_empty()) => {
                r.value(&t, &[], *lists, 0);
            }
            _ => r.out.open = true,
        }
    }
    for span in &e.mixed {
        if !expressions {
            r.out.open = true;
            continue;
        }
        r.mixed(*span);
    }
    r.out
}

/// A condition like no other.
fn unique(at: Span) -> Vec<Guard> {
    vec![Guard {
        subject: format!("the condition at {}", at.start),
        equals: None,
        on: true,
    }]
}

struct Reader<'a> {
    src: &'a str,
    out: List,
}

impl Reader<'_> {
    fn text(&self, t: &Token) -> &str {
        &self.src[t.start..t.end]
    }

    fn is(&self, t: Option<&Token>, what: &str) -> bool {
        t.is_some_and(|t| self.text(t) == what)
    }

    fn class(&mut self, name: &str, span: Span, when: &[Guard]) {
        if self.out.classes.len() >= MAX_CLASSES {
            self.out.open = true;
            return;
        }
        self.out.classes.push(Class {
            name: name.into(),
            span,
            when: when.to_vec(),
        });
    }

    /// Words between two places. The first and the last may go on beyond them.
    fn words(&mut self, span: Span, joined: (bool, bool), when: &[Guard]) {
        let text = span.of(self.src).to_string();
        if text.contains('\\') {
            self.out.open = true;
            return;
        }
        let mut at = 0;
        for word in text.split_ascii_whitespace() {
            let start = at + text[at..].find(word).unwrap_or(0);
            at = start + word.len();
            if (joined.0 && start == 0) || (joined.1 && at == text.len()) {
                self.out.open = true; // only a part of a name
                continue;
            }
            let span = Span::new(span.start + start, span.start + at);
            self.class(word, span, when);
        }
    }

    /// `a {on ? 'b' : ''} c`; plain words around are known already.
    fn mixed(&mut self, span: Span) {
        let mut i = span.start;
        while let Some(p) = self.src[i..span.end].find('{') {
            let open = i + p;
            let inside = &self.src[..span.end];
            let Some(t) = expression(inside, open + 1) else {
                self.out.open = true;
                return;
            };
            let end = t.last().map_or(open + 1, |l| l.end);
            let gap = inside[end..].len() - inside[end..].trim_start().len();
            let end = end + gap;
            if !inside[end..].starts_with('}') {
                self.out.open = true;
                return;
            }
            let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let before = space(self.src[span.start..open].chars().next_back());
            let after = space(self.src[end + 1..span.end].chars().next());
            if before && after {
                self.value(&t, &[], true, 0);
            } else {
                self.out.open = true;
            }
            i = end + 1;
        }
    }

    /// Adds what an expression gives.
    fn value(&mut self, t: &[Token], when: &[Guard], lists: bool, depth: usize) {
        if t.is_empty() {
            return;
        }
        if depth > MAX_DEPTH {
            self.out.open = true;
            return;
        }
        let tops = top(t);
        let at = |s: &Self, what: &[&str]| {
            tops.iter()
                .copied()
                .find(|i| t[*i].kind == Kind::Op && what.contains(&s.text(&t[*i])))
        };
        // `a ? b : c`, where `b` can be another one.
        if let Some(q) = at(self, &["?"]) {
            let mut open = 0;
            let colon = tops.iter().copied().filter(|i| *i > q).find(|i| {
                match self.text(&t[*i]) {
                    "?" => open += 1,
                    ":" if open == 0 => return true,
                    ":" => open -= 1,
                    _ => {}
                }
                false
            });
            let Some(colon) = colon else {
                self.out.open = true;
                return;
            };
            let place = Span::new(t[0].start, t[q].end);
            let yes = self.guard(&t[..q], true).unwrap_or_else(|| unique(place));
            let no = self.guard(&t[..q], false).unwrap_or_else(|| {
                let mut u = unique(place);
                u[0].on = false;
                u
            });
            self.value(&t[q + 1..colon], &[when, &yes].concat(), lists, depth + 1);
            self.value(&t[colon + 1..], &[when, &no].concat(), lists, depth + 1);
            return;
        }
        // `a || b` is `b` only where `a` is nothing, and `a` is not known here.
        if let Some(i) = at(self, &["||", "??"]) {
            self.value(&t[..i], when, lists, depth + 1);
            let place = Span::new(t[0].start, t[i].end);
            self.value(
                &t[i + 1..],
                &[when, &unique(place)].concat(),
                lists,
                depth + 1,
            );
            return;
        }
        if let Some(last) = tops
            .iter()
            .copied()
            .rfind(|i| t[*i].kind == Kind::Op && self.text(&t[*i]) == "&&")
        {
            let place = Span::new(t[0].start, t[last].end);
            let guard = self.guard(&t[..last], true);
            let guard = guard.unwrap_or_else(|| unique(place));
            self.value(&t[last + 1..], &[when, &guard].concat(), lists, depth + 1);
            return;
        }
        if at(self, &["+"]).is_some() {
            let mut from = 0;
            let cuts = tops.iter().copied().filter(|i| self.is(t.get(*i), "+"));
            let cuts: Vec<usize> = cuts.chain([t.len()]).collect();
            for (k, &cut) in cuts.iter().enumerate() {
                let part = &t[from..cut];
                let edges = (k > 0, cut < t.len());
                match part {
                    [one] if one.kind == Kind::Text => {
                        let inner = Span::new(one.start + 1, one.end - 1);
                        self.words(inner, edges, when);
                    }
                    _ => {
                        // Something with spaces around it, or a part of a name.
                        let space = |t: Option<&Token>, end: bool| {
                            t.is_none_or(|t| {
                                let s = self.text(t).trim_matches(['"', '\'']);
                                t.kind == Kind::Text
                                    && if end {
                                        s.ends_with(' ')
                                    } else {
                                        s.starts_with(' ')
                                    }
                            })
                        };
                        let before = from.checked_sub(2).and_then(|i| t.get(i));
                        let after = t.get(cut + 1);
                        if space(before, true) && space(after, false) {
                            self.value(part, when, lists, depth + 1);
                        } else {
                            self.out.open = true;
                        }
                    }
                }
                from = cut + 1;
            }
            return;
        }
        if t[0].kind == Kind::Open && close(t, 0) == Some(t.len() - 1) {
            let inner = &t[1..t.len() - 1];
            match self.text(&t[0]) {
                "(" => self.value(inner, when, lists, depth + 1),
                "`" => self.template(inner, when, depth),
                "[" if lists => {
                    for part in self.split(inner) {
                        self.value(part, when, lists, depth + 1);
                    }
                }
                "{" if lists => self.object(inner, when),
                _ => self.out.open = true,
            }
            return;
        }
        // `[a, b].join(" ")`, also with `.filter(Boolean)`
        if self.is(t.first(), "[")
            && let Some(end) = close(t, 0)
        {
            let rest: Vec<&str> = t[end + 1..].iter().map(|t| self.text(t)).collect();
            let rest = rest
                .strip_prefix(&[".", "filter", "(", "Boolean", ")"])
                .unwrap_or(&rest);
            if matches!(rest, [".", "join", "(", "' '" | "\" \"" | "` `", ")"]) {
                for part in self.split(&t[1..end]) {
                    self.value(part, when, false, depth + 1);
                }
                return;
            }
        }
        match t {
            [one] if one.kind == Kind::Text => {
                self.words(Span::new(one.start + 1, one.end - 1), (false, false), when);
            }
            [one] if ["undefined", "null", "false", "true"].contains(&self.text(one)) => {}
            [name, open, args @ .., last]
                if name.kind == Kind::Word
                    && self.text(open) == "("
                    && last.kind == Kind::Close
                    && close(t, 1) == Some(t.len() - 1) =>
            {
                let name = self.text(name);
                let (joins, merges) = (JOIN.contains(&name), MERGE.contains(&name));
                self.out.merged |= merges;
                if joins || merges {
                    for part in self.split(args) {
                        self.value(part, when, true, depth + 1);
                    }
                } else {
                    self.out.open = true;
                }
            }
            _ => self.out.open = true,
        }
    }

    /// `{ a, "b c": on }`
    fn object(&mut self, t: &[Token], when: &[Guard]) {
        for part in self.split(t) {
            let colon = part.get(1).filter(|c| self.text(c) == ":");
            let (key, value) = match (part, colon) {
                ([key], _) if key.kind == Kind::Word => (key, part),
                ([key, _, value @ ..], Some(_)) if !value.is_empty() => (key, value),
                _ => {
                    self.out.open = true;
                    continue;
                }
            };
            let span = match key.kind {
                Kind::Text => Span::new(key.start + 1, key.end - 1),
                Kind::Word => Span::new(key.start, key.end),
                _ => {
                    self.out.open = true;
                    continue;
                }
            };
            let guard = match value {
                [one] if self.text(one) == "true" => Vec::new(),
                [one] if self.text(one) == "false" => continue,
                _ => self
                    .guard(value, true)
                    .unwrap_or_else(|| unique(Span::new(key.start, key.end))),
            };
            self.words(span, (false, false), &[when, &guard].concat());
        }
    }

    /// The parts of a template, without the backticks.
    fn template(&mut self, t: &[Token], when: &[Guard], depth: usize) {
        let mut i = 0;
        let space = |s: &str| s.is_empty() || s.starts_with(|c: char| c.is_whitespace());
        while i < t.len() {
            if t[i].kind == Kind::Chunk {
                let joined = (i > 0, i + 1 < t.len());
                self.words(Span::new(t[i].start, t[i].end), joined, when);
                i += 1;
                continue;
            }
            let Some(end) = close(t, i) else {
                self.out.open = true;
                return;
            };
            let before = i.checked_sub(1).map_or("", |b| self.text(&t[b]));
            let after = t.get(end + 1).map_or("", |a| self.text(a));
            let free = before.is_empty() || before.ends_with(|c: char| c.is_whitespace());
            if free && space(after) {
                self.value(&t[i + 1..end], when, false, depth + 1);
            } else {
                self.out.open = true;
            }
            i = end + 1;
        }
    }

    fn split<'t>(&self, t: &'t [Token]) -> Vec<&'t [Token]> {
        let mut parts = Vec::new();
        let mut from = 0;
        for i in top(t) {
            if self.is(t.get(i), ",") {
                parts.push(&t[from..i]);
                from = i + 1;
            }
        }
        parts.push(&t[from..]);
        parts.retain(|p| !p.is_empty());
        parts
    }

    /// What follows if this is `on`. `None` where nothing can be said.
    fn guard(&self, t: &[Token], on: bool) -> Option<Vec<Guard>> {
        if self.is(t.first(), "(") && close(t, 0) == Some(t.len() - 1) {
            return self.guard(&t[1..t.len() - 1], on);
        }
        let tops = top(t);
        let find = |what: &[&str]| {
            tops.iter()
                .copied()
                .find(|i| t[*i].kind == Kind::Op && what.contains(&self.text(&t[*i])))
        };
        if find(&["?", "=>", ",", "=", "??"]).is_some() {
            return None;
        }
        // All of `a && b`, or none of `a || b`.
        for (op, all) in [("||", false), ("&&", true)] {
            if let Some(i) = find(&[op]) {
                if on != all {
                    return None;
                }
                let (a, b) = (self.guard(&t[..i], on)?, self.guard(&t[i + 1..], on)?);
                return Some([a, b].concat());
            }
        }
        if self.is(t.first(), "!") {
            return self.guard(&t[1..], !on);
        }
        // Asking twice may not give the same answer.
        let changes = |t: &Token| {
            t.kind == Kind::Chunk
                || matches!(self.text(t), "(" | "++" | "--" | "`" | "await" | "yield")
        };
        if t.is_empty() || t.iter().any(changes) {
            return None;
        }
        let words = |t: &[Token]| {
            let list: Vec<&str> = t.iter().map(|t| self.text(t)).collect();
            list.join(" ").replace(" . ", ".").replace(" ?. ", "?.")
        };
        if let Some(i) = find(&["===", "==", "!==", "!="])
            && let [value] = &t[i + 1..]
            && matches!(value.kind, Kind::Text | Kind::Number)
        {
            let same = self.text(&t[i]).starts_with('=');
            let value = self.text(value).replace('\'', "\"");
            return Some(vec![Guard {
                subject: words(&t[..i]),
                equals: Some(value),
                on: on == same,
            }]);
        }
        Some(vec![Guard {
            subject: words(t),
            equals: None,
            on,
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::scan;

    /// Each class with its conditions; `+` for others, `~` for a merge.
    fn read(src: &str, script: bool) -> String {
        let e = &scan(src, script)[0];
        let l = classes(src, e, true);
        let mut out: Vec<String> = l
            .classes
            .iter()
            .map(|c| {
                assert_eq!(c.span.of(src), c.name);
                match c.conditions().as_str() {
                    "" => c.name.clone(),
                    w => format!("{}[{w}]", c.name),
                }
            })
            .collect();
        out.extend(l.open.then(|| "+".into()));
        out.extend(l.merged.then(|| "~".into()));
        out.join(" ")
    }

    #[test]
    fn expressions() {
        for (code, want) in [
            ("'a b'", "a b"),
            ("on ? 'a' : 'b c'", "a[on] b[not on] c[not on]"),
            ("`a ${on ? 'b' : ''} c`", "a b[on] c"),
            ("`a-${size} c`", "c +"),
            ("`a ${size}`", "a +"),
            ("'a ' + (on ? 'b' : 'c')", "a b[on] c[not on]"),
            ("'a-' + size + ' b'", "b +"),
            (
                "clsx('a', on && 'b', { c: !on, 'd e': x })",
                "a b[on] c[not on] d[x] e[x]",
            ),
            ("clsx(['a', on && ['b']])", "a b[on]"),
            ("cn('a', className)", "a + ~"),
            ("['a', on && 'b'].filter(Boolean).join(' ')", "a b[on]"),
            ("t === 'x' ? 'a' : 'b'", "a[t is \"x\"] b[t is not \"x\"]"),
            ("a && b && 'c'", "c[a, b]"),
            ("!(a || b) && 'c'", "c[not a, not b]"),
            (
                "f() ? 'a' : 'b'",
                "a[the condition at 14] b[not the condition at 14]",
            ),
            ("x || 'a'", "a[the condition at 14] +"),
            ("styles.a", "+"),
            ("a ? b ? 'c' : 'd' : 'e'", "c[a, b] d[a, not b] e[not a]"),
        ] {
            assert_eq!(
                read(&format!("<b className={{{code}}} />"), true),
                want,
                "{code}"
            );
        }
        for (src, want) in [
            (
                "<b class='a {on ? \"b\" : \"\"}' class:c={!on} class:d>",
                "a c[not on] d[d] b[on]",
            ),
            (
                "<b class='a' :class=\"[on && 'b', { c: d.e }]\">",
                "a b[on] c[d.e]",
            ),
            ("<b class='a {x}-b'>", "a +"),
        ] {
            assert_eq!(read(src, false), want, "{src}");
        }
    }

    #[test]
    fn together_or_not() {
        let src = "<b className={clsx('a', on ? 'b' : 'c', on && x && 'd', t == 'y' && 'e', t == 'z' && 'f')} />";
        let l = classes(src, &scan(src, true)[0], false).classes;
        let get = |n: &str| l.iter().find(|c| c.name == n).unwrap();
        assert!(get("b").excludes(get("c")) && get("c").excludes(get("d")));
        assert!(get("e").excludes(get("f")) && !get("b").excludes(get("e")));
        assert!(get("a").accompanies(get("d")) && get("b").accompanies(get("d")));
        assert!(!get("d").accompanies(get("b")) && !get("b").accompanies(get("a")));
    }
}
