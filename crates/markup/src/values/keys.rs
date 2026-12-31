//! Names of properties that may become classes, as in `const m = { big: on }`
//! with `className={clsx(m)}`. This looks for more than the classes that an
//! expression certainly gives, for whoever has to look at all of them.

use super::Values;
use super::code::all_words;
use super::lexer::*;
use super::roles::Meaning;
use std::collections::HashSet;
use ubis_syntax::Span;

/// A name of a property without quotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Property {
    pub file: usize,
    pub span: Span,
    /// It is assigned: `m.big = on`
    pub member: bool,
}

/// How many names are followed one after another.
const STEPS: usize = 4;
/// How many tokens are looked at in a project.
const WORK: usize = 4_000_000;

struct Search {
    seen: HashSet<(usize, String)>,
    next: Vec<(usize, String)>,
    values: HashSet<(usize, usize)>,
    work: usize,
    out: Vec<Property>,
}

impl Search {
    fn name(&mut self, file: usize, name: &str) {
        let key = (file, name.to_string());
        if self.seen.insert(key.clone()) {
            self.next.push(key);
        }
    }
}

impl Values<'_> {
    /// The properties in whatever these expressions may take their classes from.
    pub fn properties(&self, given: &[(usize, Span)]) -> Vec<Property> {
        let mut s = Search {
            seen: HashSet::new(),
            next: Vec::new(),
            values: HashSet::new(),
            work: WORK,
            out: Vec::new(),
        };
        for (file, span) in given {
            for (_, word) in all_words(span.of(&self.files[*file].text)) {
                s.name(*file, word);
            }
        }
        for _ in 0..STEPS {
            for (file, name) in std::mem::take(&mut s.next) {
                self.keys_of(&mut s, file, &name);
            }
        }
        s.out.sort_by_key(|p| (p.file, p.span.start, p.member));
        s.out.dedup();
        s.out
    }

    fn keys_of(&self, s: &mut Search, file: usize, name: &str) {
        let Some(code) = self.code(file) else { return };
        let t = self.tokens(file, &code);
        for &start in code.words(name) {
            let i = code.tokens.partition_point(|t| t.start < start);
            let here = |t: &Token| t.start == start && t.kind == Kind::Word;
            if !code.tokens.get(i).is_some_and(here) {
                continue;
            }
            if t.before(i, 1) == "as" && name != "default" {
                s.name(file, t.before(i, 2));
            }
            // `m.value.big = on`
            let mut last = i;
            while t.text(last + 1) == "." && t.kind(last + 2) == Some(Kind::Word) {
                last += 2;
            }
            let token = |i: usize| code.tokens.get(i);
            match t.text(last + 1) {
                "=" if last > i => {
                    let own = code.tokens[last];
                    s.out.push(Property {
                        file,
                        span: Span::new(own.start, own.end),
                        member: true,
                    });
                    if let Some(value) = token(last + 2) {
                        self.keys_in(s, file, value.start);
                    }
                }
                "=" | ":" if last == i => {
                    if let Some(value) = token(i + 2) {
                        self.keys_in(s, file, value.start);
                    }
                }
                _ if name == "default" && t.before(i, 1) == "export" => {
                    if let Some(value) = token(i + 1) {
                        self.keys_in(s, file, value.start);
                    }
                }
                _ => {}
            }
        }
        let known = self.meaning(file, name);
        for m in known.iter().flat_map(|k| &k.meanings) {
            match m {
                Meaning::Value(at) => self.keys_in(s, file, *at),
                Meaning::Function(open) => {
                    let block = block_after(&self.files[file].text, *open);
                    let values = block.and_then(|b| self.returns(file, b));
                    for v in values.iter().flatten() {
                        if let Some(first) = v.first() {
                            self.keys_in(s, file, first.start);
                        }
                    }
                }
                Meaning::Import { name, from } => {
                    for there in self.targets(file, from) {
                        s.name(there, name);
                    }
                }
                _ => {}
            }
        }
    }

    /// Those in the expression at this place.
    fn keys_in(&self, s: &mut Search, file: usize, at: usize) {
        if s.work == 0 || !s.values.insert((file, at)) {
            return;
        }
        let tokens = self.expression(file, at).unwrap_or_default();
        s.work = s.work.saturating_sub(tokens.len());
        let is = |i: Option<usize>, all: &[&str]| {
            let token = i.and_then(|i| tokens.get(i));
            token.is_some_and(|t| all.contains(&self.text(file, t)))
        };
        let mut open = Vec::new();
        for (i, token) in tokens.iter().enumerate() {
            match token.kind {
                Kind::Open => open.push(is(Some(i), &["{"])),
                Kind::Close => {
                    open.pop();
                }
                Kind::Word => {
                    let before = i.checked_sub(1);
                    let object = open.last() == Some(&true) && is(before, &["{", ","]);
                    let shorthand = is(Some(i + 1), &[",", "}"]);
                    if object && (shorthand || is(Some(i + 1), &[":"])) {
                        s.out.push(Property {
                            file,
                            span: Span::new(token.start, token.end),
                            member: false,
                        });
                    }
                    if (!object || shorthand) && !is(before, &[".", "?."]) {
                        s.name(file, self.text(file, token));
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_analysis::Source;

    #[test]
    fn properties_that_may_become_classes() {
        for (code, want) in [
            ("const m = { big: on }; x = <i className={clsx(m)}/>", "big"),
            (
                "const m: M = { big, b: 1 }; x = <i className={clsx(m)}/>",
                "b big",
            ),
            (
                "const m = {}; m.big = on; x = <i className={clsx(m)}/>",
                ".big",
            ),
            (
                "function f() { return { big: on } } x = <i className={cx(f())}/>",
                "big",
            ),
            (
                "const a = { big: on }, m = a; x = <i className={cx(m)}/>",
                "big",
            ),
            (
                "const a = { big: on }; f(q, r, s); x = <i className={cx('m')}/>",
                "",
            ),
        ] {
            let files = [Source {
                path: "a.tsx".into(),
                text: code.into(),
            }];
            let at = code.find("className={").unwrap() + 11;
            let end = code.rfind('}').unwrap();
            let found = Values::new(&files).properties(&[(0, Span::new(at, end))]);
            let mut found: Vec<String> = found
                .iter()
                .map(|k| format!("{}{}", if k.member { "." } else { "" }, k.span.of(code)))
                .collect();
            found.sort();
            assert_eq!(found.join(" "), want, "{code}");
        }
    }

    #[test]
    fn in_other_files_and_in_vue() {
        let file = |path: &str, text: &str| Source {
            path: path.into(),
            text: text.into(),
        };
        let page = "<script>import m from './m'; export default { data() { return { n: { \
                    big: true } } } }</script><template><i :class=\"[m, n]\"/></template>";
        let files = [
            file("src/a.vue", page),
            file("src/m.js", "const m = { small: 1 }; export default m;"),
        ];
        let at = page.find("[m").unwrap();
        let found = Values::new(&files).properties(&[(0, Span::new(at, at + 6))]);
        let found: Vec<&str> = found
            .iter()
            .map(|k| k.span.of(&files[k.file].text))
            .collect();
        assert_eq!(found, ["big", "small"]);
    }
}
