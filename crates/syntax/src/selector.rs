//! Selector text to the kernel's selector model.

use crate::{Kind, Token, lex};
use ubis_cascade::selector::{AttrOp, Combinator, Complex, Simple, Specificity, list_specificity};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectorError {
    pub message: &'static str,
    /// No browser accepts it, so the rule is dropped. Otherwise it may only be
    /// something that is not modeled here.
    pub invalid: bool,
}

fn invalid(message: &'static str) -> SelectorError {
    SelectorError {
        message,
        invalid: true,
    }
}

fn not_modeled(message: &'static str) -> SelectorError {
    SelectorError {
        message,
        invalid: false,
    }
}

type Result<T> = std::result::Result<T, SelectorError>;

/// Parse a selector list. `parent` is what `&` stands for; when given, a
/// selector without `&` is relative to it, as in CSS nesting.
pub fn parse_list(text: &str, parent: Option<&[Complex]>) -> Result<Vec<Complex>> {
    parse(text, parent, false)
}

/// Parse the selectors of a rule directly in `@scope`, or those after `to`.
/// Without `&` and `:scope`, they are about what is inside the root.
pub fn parse_scoped(text: &str) -> Result<Vec<Complex>> {
    parse(text, Some(&[scope_root()]), true)
}

/// Text of [`scope_root`], as an opaque part.
pub const SCOPE_ROOT: &str = ":where(:scope)";

/// What `&` stands for directly in `@scope`; it adds no specificity.
pub fn scope_root() -> Complex {
    Complex::simple(vec![opaque(SCOPE_ROOT, Some(Specificity::default()))])
}

/// A pseudo-class about the elements around or inside an element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Structural {
    /// `:has(> .a)`. Each selector starts with [`HAS_ANCHOR`].
    Has(Vec<Complex>),
    /// `:nth-child(An+B of S)` and its relatives.
    Nth {
        last: bool,
        of_type: bool,
        a: i64,
        b: i64,
        of: Option<Vec<Complex>>,
    },
}

/// Pseudo-elements that no browser takes with one of [`STATES`] after them;
/// `tests/browser/selectors.test.mjs` compares.
const STATELESS: [&str; 12] = [
    "before",
    "after",
    "first-line",
    "first-letter",
    "selection",
    "marker",
    "backdrop",
    "target-text",
    "spelling-error",
    "grammar-error",
    "highlight",
    "slotted",
];
const STATES: [&str; 10] = [
    "hover",
    "active",
    "focus",
    "focus-visible",
    "focus-within",
    "first-child",
    "empty",
    "checked",
    "enabled",
    "only-child",
];

/// Text of the opaque part that stands for the element with `:has()`.
pub const HAS_ANCHOR: &str = ":has-anchor";

/// Read the text of an opaque part such as `nth-child(2n + 1)`. `None` when it
/// is something else, not valid, or needs to know what `&` is.
pub fn structural(text: &str) -> Option<Structural> {
    let (name, rest) = text.trim_start_matches(':').split_once('(')?;
    let inner = rest.strip_suffix(')')?;
    if inner.contains('&') {
        return None;
    }
    let name = name.to_ascii_lowercase();
    if name == "has" {
        let anchor = Complex::simple(vec![opaque(HAS_ANCHOR, Some(Specificity::default()))]);
        return parse(inner, Some(&[anchor]), false)
            .ok()
            .map(Structural::Has);
    }
    let (last, of_type) = match name.as_str() {
        "nth-child" => (false, false),
        "nth-last-child" => (true, false),
        "nth-of-type" => (false, true),
        "nth-last-of-type" => (true, true),
        _ => return None,
    };
    let tokens = lex(inner).tokens;
    let of = tokens
        .iter()
        .find(|t| matches!(&t.kind, Kind::Ident(s) if s.eq_ignore_ascii_case("of")));
    let (steps, of) = match of {
        Some(_) if of_type => return None,
        Some(t) => (
            &inner[..t.span.start],
            Some(parse_list(&inner[t.span.end..], None).ok()?),
        ),
        None => (inner, None),
    };
    let (a, b) = steps_of(steps)?;
    Some(Structural::Nth {
        last,
        of_type,
        a,
        b,
        of,
    })
}

/// `2n + 1`, `even`, `-n+3`, `4`.
fn steps_of(text: &str) -> Option<(i64, i64)> {
    let text = text.trim().to_ascii_lowercase();
    // Small enough to calculate with.
    let number = |digits: &str| {
        let fine = !digits.is_empty() && digits.len() < 10;
        (fine && digits.bytes().all(|c| c.is_ascii_digit()))
            .then(|| digits.parse::<i64>().ok())
            .flatten()
    };
    let signed = |t: &str| match t.strip_prefix('-') {
        Some(t) => number(t).map(|n| -n),
        None => number(t.strip_prefix('+').unwrap_or(t)),
    };
    match text.as_str() {
        "even" => return Some((2, 0)),
        "odd" => return Some((2, 1)),
        _ => {}
    }
    let Some((a, b)) = text.split_once('n') else {
        return signed(&text).map(|b| (0, b));
    };
    let a = match a {
        "" | "+" => 1,
        "-" => -1,
        a => signed(a)?,
    };
    let b = b.trim();
    if b.is_empty() {
        return Some((a, 0));
    }
    let (sign, digits) = match b.strip_prefix('-') {
        Some(d) => (-1, d),
        None => (1, b.strip_prefix('+')?),
    };
    number(digits.trim_start()).map(|b| (a, sign * b))
}

/// The two lists of `@scope (.a, .b) to (.c)`, either of which may be missing.
pub fn scope_prelude(text: &str) -> Option<(Option<&str>, Option<&str>)> {
    let tokens: Vec<Token> = lex(text)
        .tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let p = Parser {
        src: text,
        tokens: &tokens,
        parent: None,
        scoped: false,
    };
    let mut i = 0;
    let group = |i: &mut usize| {
        if tokens.get(*i)?.kind != Kind::Open('(') {
            return None;
        }
        let close = p.close(*i);
        let end = tokens.get(close)?.span.start;
        let inner = &text[tokens[*i].span.end..end];
        *i = close + 1;
        Some(inner)
    };
    let root = group(&mut i);
    let mut limit = None;
    if matches!(tokens.get(i), Some(t) if matches!(&t.kind, Kind::Ident(s) if s.eq_ignore_ascii_case("to")))
    {
        i += 1;
        limit = Some(group(&mut i)?);
    }
    (i == tokens.len()).then_some((root, limit))
}

fn parse(text: &str, parent: Option<&[Complex]>, scoped: bool) -> Result<Vec<Complex>> {
    let tokens: Vec<Token> = lex(text)
        .tokens
        .into_iter()
        .filter(|t| t.kind != Kind::Comment)
        .collect();
    let p = Parser {
        src: text,
        tokens: &tokens,
        parent,
        scoped,
    };
    p.list(0, tokens.len(), parent.is_some())
}

struct Parser<'a> {
    src: &'a str,
    tokens: &'a [Token],
    parent: Option<&'a [Complex]>,
    /// `:scope` counts as naming the parent.
    scoped: bool,
}

impl Parser<'_> {
    fn kind(&self, i: usize) -> &Kind {
        &self.tokens[i].kind
    }

    fn close(&self, open: usize) -> usize {
        let mut depth = 0;
        for i in open..self.tokens.len() {
            match self.kind(i) {
                Kind::Open(_) | Kind::Function(_) => depth += 1,
                Kind::Close(_) => {
                    depth -= 1;
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
        }
        self.tokens.len()
    }

    fn text(&self, a: usize, b: usize) -> &str {
        if a >= b {
            ""
        } else {
            &self.src[self.tokens[a].span.start..self.tokens[b - 1].span.end]
        }
    }

    fn list(&self, a: usize, b: usize, nested: bool) -> Result<Vec<Complex>> {
        let mut out = Vec::new();
        let (mut start, mut i) = (a, a);
        while i <= b {
            if i == b || *self.kind(i) == Kind::Comma {
                out.push(self.complex(start, i, nested)?);
                start = i + 1;
                i += 1;
            } else if matches!(self.kind(i), Kind::Open(_) | Kind::Function(_)) {
                i = self.close(i) + 1;
            } else {
                i += 1;
            }
        }
        Ok(out)
    }

    fn complex(&self, a: usize, b: usize, nested: bool) -> Result<Complex> {
        let blank = |i: usize| *self.kind(i) == Kind::Whitespace;
        let (mut i, mut b) = (a, b);
        while i < b && blank(i) {
            i += 1;
        }
        while b > i && blank(b - 1) {
            b -= 1;
        }
        if i == b {
            return Err(invalid("empty selector"));
        }

        let mut parts: Vec<(Option<Combinator>, Vec<Simple>)> = Vec::new();
        let mut pseudo_element = None;
        // `&` anywhere counts, including inside `:not(&)`.
        let used_parent = (i..b).any(|k| match self.kind(k) {
            Kind::Delim('&') => true,
            Kind::Colon if self.scoped && k + 1 < b => {
                matches!(self.kind(k + 1), Kind::Ident(s) if s.eq_ignore_ascii_case("scope"))
            }
            _ => false,
        });
        let mut pending: Option<Combinator> = None;
        if let Some((c, next)) = self.combinator(i) {
            if !nested {
                return Err(invalid("selector starts with a combinator"));
            }
            pending = Some(c);
            i = next;
        }
        let relative = pending.is_some();
        while i < b {
            if pseudo_element.is_some() {
                return Err(not_modeled("nothing may follow a pseudo-element"));
            }
            let (compound, pe, next) = self.compound(i, b)?;
            pseudo_element = pe;
            parts.push((pending.take(), compound));
            i = next;
            if i >= b {
                break;
            }
            let mut saw_space = false;
            while i < b && blank(i) {
                i += 1;
                saw_space = true;
            }
            pending = match self.combinator(i) {
                Some((c, next)) => {
                    i = next;
                    if i >= b {
                        return Err(invalid("selector ends with a combinator"));
                    }
                    // WebKit reads `a > > b` in a rule as `& > b`.
                    if nested && self.combinator(i).is_some() {
                        return Err(not_modeled("two combinators in a row"));
                    }
                    Some(c)
                }
                None if saw_space => Some(Combinator::Descendant),
                None => return Err(invalid("unexpected token in selector")),
            };
        }
        if parts.is_empty() {
            return Err(invalid("selector ends with a combinator"));
        }

        if nested && (relative || !used_parent) {
            let parent = Simple::Is(self.parent.unwrap_or_default().to_vec());
            parts[0].0 = parts[0].0.or(Some(Combinator::Descendant));
            parts.insert(0, (None, vec![parent]));
        }
        let mut it = parts.into_iter();
        let first = it.next().map(|p| p.1).unwrap_or_default();
        let rest = it
            .map(|(c, s)| (c.unwrap_or(Combinator::Descendant), s))
            .collect();
        Ok(Complex {
            first,
            rest,
            pseudo_element,
        })
    }

    /// An explicit combinator at `i`, and the index after it and whitespace.
    fn combinator(&self, i: usize) -> Option<(Combinator, usize)> {
        let c = match self.tokens.get(i)?.kind {
            Kind::Delim('>') => Combinator::Child,
            Kind::Delim('+') => Combinator::Next,
            Kind::Delim('~') => Combinator::Later,
            _ => return None,
        };
        let mut next = i + 1;
        while matches!(self.tokens.get(next), Some(t) if t.kind == Kind::Whitespace) {
            next += 1;
        }
        Some((c, next))
    }

    fn compound(&self, start: usize, end: usize) -> Result<(Vec<Simple>, Option<String>, usize)> {
        let mut out = Vec::new();
        let mut pseudo_element: Option<String> = None;
        let mut start = start;
        // `svg|path`: which namespace it is, is not known here. `*|` is any.
        let bar = |i: usize| i < end && *self.kind(i) == Kind::Delim('|');
        let prefix = usize::from(!bar(start));
        if bar(start + prefix)
            && matches!(self.kind(start), Kind::Ident(_) | Kind::Delim('*' | '|'))
        {
            let name = start + prefix + 1;
            if name >= end || !matches!(self.kind(name), Kind::Ident(_) | Kind::Delim('*')) {
                return Err(invalid("expected a name after `|`"));
            }
            out.push(opaque(self.text(start, name), Some(Specificity::default())));
            start = name;
        }
        let mut i = start;
        while i < end {
            match self.kind(i) {
                Kind::Ident(s) if i == start => {
                    out.push(Simple::Type(s.to_ascii_lowercase()));
                }
                Kind::Delim('*') if i == start => out.push(Simple::Universal),
                Kind::Delim('&') => out.push(match self.parent {
                    Some(p) => Simple::Is(p.to_vec()),
                    None => opaque("&", None),
                }),
                Kind::Hash(id, true) => out.push(Simple::Id(id.clone())),
                Kind::Delim('.') => {
                    if pseudo_element.is_some() {
                        return Err(invalid("a class cannot follow a pseudo-element"));
                    }
                    i += 1;
                    match self.tokens.get(i).map(|t| &t.kind) {
                        Some(Kind::Ident(c)) if i < end => out.push(Simple::Class(c.clone())),
                        _ => return Err(invalid("expected a class name after `.`")),
                    }
                }
                Kind::Open('[') => {
                    if pseudo_element.is_some() {
                        return Err(invalid("an attribute cannot follow a pseudo-element"));
                    }
                    let close = self.close(i);
                    out.push(self.attribute(i + 1, close)?);
                    i = close;
                }
                Kind::Colon => {
                    i = self.pseudo(i + 1, end, &mut out, &mut pseudo_element)?;
                    continue;
                }
                _ => break,
            }
            if pseudo_element.is_some() {
                return Err(not_modeled("nothing may follow a pseudo-element"));
            }
            i += 1;
        }
        if out.is_empty() && pseudo_element.is_none() {
            return Err(invalid("expected a selector"));
        }
        Ok((out, pseudo_element, i))
    }

    /// `i` is just after the first colon. Returns the index after the pseudo.
    fn pseudo(
        &self,
        mut i: usize,
        end: usize,
        out: &mut Vec<Simple>,
        element: &mut Option<String>,
    ) -> Result<usize> {
        let double = i < end && *self.kind(i) == Kind::Colon;
        if double {
            i += 1;
        }
        if i >= end {
            return Err(invalid("expected a name after `:`"));
        }
        let name_class = Specificity(0, 1, 0);
        match self.kind(i) {
            Kind::Ident(name) => {
                let name = name.to_ascii_lowercase();
                let legacy = matches!(
                    name.as_str(),
                    "before" | "after" | "first-line" | "first-letter"
                );
                if double || legacy {
                    if element.is_some() {
                        return Err(not_modeled("nested pseudo-elements are not modeled"));
                    }
                    *element = Some(format!("::{name}"));
                } else if element.is_some() {
                    // `::-webkit-scrollbar-thumb:hover`: state of the box.
                    let of = element.as_deref().unwrap_or_default();
                    let word = of.trim_start_matches(':').split('(').next();
                    if word.is_some_and(|w| STATELESS.contains(&w))
                        && STATES.contains(&name.as_str())
                    {
                        return Err(invalid("a pseudo-element like this has no states"));
                    }
                    out.push(opaque(&format!(":{name}"), Some(name_class)));
                } else {
                    out.push(Simple::PseudoClass(name));
                }
                Ok(i + 1)
            }
            Kind::Function(name) => {
                let close = self.close(i);
                let name = name.to_ascii_lowercase();
                let text = self.text(i, (close + 1).min(self.tokens.len()));
                if double {
                    if element.is_some() {
                        return Err(not_modeled("nested pseudo-elements are not modeled"));
                    }
                    *element = Some(format!("::{text}"));
                    return Ok(close + 1);
                }
                if element.is_some() {
                    // Browsers differ in what they take here.
                    out.push(opaque(&format!(":{text}"), None));
                    return Ok(close + 1);
                }
                let args = || self.list(i + 1, close, false);
                out.push(match name.as_str() {
                    // :is() and :where() forgive invalid members; keeping the
                    // whole thing opaque is the honest answer in that case.
                    "is" | "where" if i + 1 < close => match (args(), name.as_str()) {
                        (Ok(l), "is") => Simple::Is(l),
                        (Ok(l), _) => Simple::Where(l),
                        (Err(_), "where") => opaque(text, Some(Specificity::default())),
                        (Err(_), _) => opaque(text, None),
                    },
                    "not" => {
                        let list = args()?;
                        if list.iter().any(|s| s.pseudo_element.is_some()) {
                            return Err(invalid("`:not()` cannot contain a pseudo-element"));
                        }
                        Simple::Not(list)
                    }
                    "has" => {
                        let inner = Parser { parent: Some(&[]), ..*self };
                        let s = inner.list(i + 1, close, true).ok();
                        opaque(text, s.and_then(|l| list_specificity(&l)))
                    }
                    "nth-child" | "nth-last-child" => {
                        let of = (i + 1..close).find(
                            |k| matches!(self.kind(*k), Kind::Ident(s) if s.eq_ignore_ascii_case("of")),
                        );
                        let of = match of {
                            Some(k) => {
                                let l = self.list(k + 1, close, false).ok();
                                l.and_then(|l| list_specificity(&l))
                            }
                            None => Some(Specificity::default()),
                        };
                        opaque(text, of.map(|s| s + name_class))
                    }
                    "nth-of-type" | "nth-last-of-type" | "lang" | "dir" | "state" => {
                        opaque(text, Some(name_class))
                    }
                    _ => opaque(text, None),
                });
                Ok(close + 1)
            }
            _ => Err(invalid("expected a name after `:`")),
        }
    }

    fn attribute(&self, a: usize, b: usize) -> Result<Simple> {
        let err = not_modeled("malformed attribute selector");
        let t: Vec<&Kind> = (a..b)
            .map(|i| self.kind(i))
            .filter(|k| **k != Kind::Whitespace)
            .collect();
        let Some((Kind::Ident(name), rest)) = t.split_first() else {
            return Err(err);
        };
        let name = name.to_ascii_lowercase();
        if rest.is_empty() {
            return Ok(Simple::Attr {
                name,
                op: AttrOp::Exists,
                value: String::new(),
                ignore_case: None,
            });
        }
        let (op, rest) = match rest {
            [Kind::Delim('='), r @ ..] => (AttrOp::Equals, r),
            [Kind::Delim(c), Kind::Delim('='), r @ ..] => (
                match c {
                    '~' => AttrOp::Includes,
                    '|' => AttrOp::Dash,
                    '^' => AttrOp::Prefix,
                    '$' => AttrOp::Suffix,
                    '*' => AttrOp::Substring,
                    _ => return Err(err),
                },
                r,
            ),
            // cssparser reports `~=` and friends as single match tokens.
            [Kind::Other, r @ ..] => {
                let raw = self.text(a, b);
                let op = ["~=", "|=", "^=", "$=", "*="]
                    .into_iter()
                    .filter_map(|o| raw.find(o).map(|p| (p, o)))
                    .min()
                    .ok_or(err.clone())?;
                (
                    match op.1 {
                        "~=" => AttrOp::Includes,
                        "|=" => AttrOp::Dash,
                        "^=" => AttrOp::Prefix,
                        "$=" => AttrOp::Suffix,
                        _ => AttrOp::Substring,
                    },
                    r,
                )
            }
            _ => return Err(err),
        };
        let (value, flag) = match rest {
            [Kind::Ident(v) | Kind::String(v)] => (v, None),
            [Kind::Ident(v) | Kind::String(v), Kind::Ident(f)] => (v, Some(f)),
            _ => return Err(err),
        };
        let ignore_case = match flag.map(|f| f.to_ascii_lowercase()).as_deref() {
            None => None,
            Some("i") => Some(true),
            Some("s") => Some(false),
            Some(_) => return Err(err),
        };
        Ok(Simple::Attr {
            name,
            op,
            value: value.clone(),
            ignore_case,
        })
    }
}

fn opaque(text: &str, specificity: Option<Specificity>) -> Simple {
    Simple::Opaque {
        text: text.to_string(),
        specificity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_cascade::{Tri, selector::intersect};

    fn spec(s: &str) -> Option<(u32, u32, u32)> {
        let l = parse_list(s, None).unwrap_or_else(|e| panic!("{s}: {e:?}"));
        assert_eq!(l.len(), 1, "{s}");
        l[0].specificity().map(|s| (s.0, s.1, s.2))
    }

    #[test]
    fn invalid_and_not_modeled_are_told_apart() {
        for (s, want) in [
            ("p,", true),
            ("> p", true),
            ("} p", true),
            (".a\\\nb", true),
            ("p || p", true),
            (":not(> p)", true),
            ("*|", true),
            ("[*|a]", false),
            ("p::part(a)::before", false),
            ("p::part(a)::part(b)", false),
            (".a::after:hover", true),
            ("::selection:focus", true),
            ("::before.a", true),
            ("::before[a]", true),
            (":not(::before)", true),
        ] {
            assert_eq!(parse_list(s, None).unwrap_err().invalid, want, "{s}");
        }
    }

    #[test]
    fn specificity() {
        for (s, want) in [
            ("*", (0, 0, 0)),
            ("svg|path", (0, 0, 1)),
            ("*|*.a", (0, 1, 0)),
            ("|a > *|b", (0, 0, 2)),
            ("li", (0, 0, 1)),
            ("ul ol+li", (0, 0, 3)),
            ("H1 + *[REL=up]", (0, 1, 1)),
            ("ul ol li.red", (0, 1, 3)),
            ("#x34y", (1, 0, 0)),
            ("#s12:not(FOO)", (1, 0, 1)),
            (".foo :is(.bar, #baz)", (1, 1, 0)),
            (":where(#a .b) c", (0, 0, 1)),
            ("a::before", (0, 0, 2)),
            ("a:before", (0, 0, 2)),
            ("a:nth-child(2n+1)", (0, 1, 1)),
            (":nth-child(1 of .a)", (0, 2, 0)),
            (":nth-last-child(1 of .a, #b)", (1, 1, 0)),
            (":has(> img, #x)", (1, 0, 0)),
            ("[a~='b'][c^=d i]", (0, 2, 0)),
        ] {
            assert_eq!(spec(s), Some(want), "{s}");
        }
        assert_eq!(spec(":host(.x)"), None);
    }

    #[test]
    fn structural_pseudo_classes() {
        for (text, want) in [
            ("odd", Some((2, 1))),
            (" EVEN ", Some((2, 0))),
            ("n", Some((1, 0))),
            ("+n", Some((1, 0))),
            ("-n+3", Some((-1, 3))),
            ("2n + 1", Some((2, 1))),
            ("2n+ 1", Some((2, 1))),
            ("-2N -1", Some((-2, -1))),
            ("+5", Some((0, 5))),
            ("", None),
            ("2 n", None),
            ("+ n", None),
            ("+ 5", None),
            ("n + -1", None),
            ("n 1", None),
            ("2n1", None),
            ("n+", None),
            ("né", None),
            ("99999999999", None),
        ] {
            assert_eq!(steps_of(text), want, "{text}");
        }
        for (text, fine) in [
            ("nth-child(2n+1 of .a, .b > .c)", true),
            ("nth-last-of-type(2)", true),
            ("nth-of-type(2 of .a)", false),
            ("nth-child(2 of )", false),
            ("has(> .a, + .b, .c .d)", true),
            ("has()", false),
            ("has(& > .a)", false),
            ("lang(en)", false),
            ("scope", false),
        ] {
            assert_eq!(structural(text).is_some(), fine, "{text}");
        }
    }

    #[test]
    fn rejects_invalid() {
        for s in [
            "",
            "a,",
            ".",
            "> a",
            "a >",
            "a::before b",
            "[=x]",
            "a:not()",
            "1a",
            "#1",
        ] {
            assert!(parse_list(s, None).is_err(), "{s}");
        }
    }

    #[test]
    fn nesting() {
        let parent = parse_list(".a, #b", None).unwrap();
        let s = |t: &str| {
            parse_list(t, Some(&parent)).unwrap()[0]
                .specificity()
                .unwrap()
        };
        assert_eq!(s("&:hover"), Specificity(1, 1, 0));
        assert_eq!(s(".x"), Specificity(1, 1, 0));
        assert_eq!(s("> .x"), Specificity(1, 1, 0));
        assert_eq!(s(".x &"), Specificity(1, 1, 0));
        assert_eq!(s(".x:not(&)"), Specificity(1, 1, 0)); // not also a descendant
    }

    #[test]
    fn intersection_through_syntax() {
        let r = |a: &str, b: &str| {
            let (a, b) = (parse_list(a, None).unwrap(), parse_list(b, None).unwrap());
            intersect(&a[0], &b[0]).result
        };
        assert_eq!(r("a.x", "button.x"), Tri::No);
        assert_eq!(r("[data-a^=foo]", "[data-a=food]"), Tri::Yes);
        assert_eq!(r("[data-a^=foo]", "[data-a=bar]"), Tri::No);
        assert_eq!(r(".a:not(.b)", ".b"), Tri::No);
        assert_eq!(r(".a:not(.b .c)", ".c"), Tri::Unknown);
        assert_eq!(r(":is(.a, .b):not(.a)", ".c"), Tri::Yes);
    }

    #[test]
    fn two_combinators_in_a_row() {
        let parent = parse_list(".x", None).unwrap();
        assert!(parse_list("a > > b", None).unwrap_err().invalid);
        assert!(!parse_list("a > > b", Some(&parent)).unwrap_err().invalid);
    }
}
