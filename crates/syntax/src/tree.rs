use crate::{Kind, Lexed, Span, Token, lex};
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Sheet {
    pub items: Vec<Item>,
    pub tokens: Vec<Token>,
    pub unclosed: Vec<Span>,
    pub too_deep: Vec<Span>,
}

#[derive(Clone, Debug)]
pub enum Item {
    Declaration(Declaration),
    Style(StyleRule),
    At(AtRule),
    /// Source the browser would discard while recovering from an error.
    Invalid(Invalid),
}

#[derive(Clone, Debug)]
pub struct Declaration {
    /// As written, except that non-custom properties are lower-cased.
    pub name: String,
    pub name_span: Span,
    /// Value without surrounding whitespace and without `!important`.
    pub value: Span,
    pub value_tokens: Range<usize>,
    pub important: bool,
    /// Includes the trailing semicolon when there is one.
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct StyleRule {
    pub prelude: Span,
    pub prelude_tokens: Range<usize>,
    /// Between the braces.
    pub body: Span,
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct AtRule {
    /// Lower-cased, without the `@`.
    pub name: String,
    pub name_span: Span,
    pub prelude: Span,
    pub prelude_tokens: Range<usize>,
    pub body: Option<Span>,
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Invalid {
    pub span: Span,
    pub reason: &'static str,
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Declaration(d) => d.span,
            Item::Style(r) => r.span,
            Item::At(r) => r.span,
            Item::Invalid(i) => i.span,
        }
    }
}

/// What a run of items may contain, and how it recovers from errors.
#[derive(Clone, Copy, PartialEq)]
enum Context {
    /// The stylesheet itself.
    Top,
    /// Inside `@media` and the like, outside any style rule. As at the top,
    /// there are no declarations, and a stray semicolon belongs to the next
    /// rule's selector. The current css-syntax-3 draft would end the error at
    /// the semicolon; no browser does (tests/browser/optimizer.test.mjs).
    Rules,
    /// Inside a style rule or an at-rule with declarations.
    Block,
}

/// At-rules that contain rules when they are not inside a style rule.
/// Not `@scope`: declarations in it are for its root.
const GROUPS: [&str; 5] = ["media", "supports", "container", "layer", "starting-style"];

pub fn parse(src: &str) -> Sheet {
    let Lexed {
        tokens,
        unclosed,
        too_deep,
    } = lex(src);
    let mut p = Tree {
        tokens: &tokens,
        pair: pair(&tokens),
    };
    let items = p.items(0..tokens.len(), Context::Top);
    Sheet {
        items,
        tokens,
        unclosed,
        too_deep,
    }
}

/// For each opening token, the index of its closing token.
fn pair(tokens: &[Token]) -> Vec<usize> {
    let mut out = vec![0; tokens.len()];
    let mut stack = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            Kind::Open(_) | Kind::Function(_) => stack.push(i),
            Kind::Close(_) => {
                if let Some(o) = stack.pop() {
                    out[o] = i;
                }
            }
            _ => {}
        }
    }
    out
}

struct Tree<'t> {
    tokens: &'t [Token],
    pair: Vec<usize>,
}

impl Tree<'_> {
    fn kind(&self, i: usize) -> &Kind {
        &self.tokens[i].kind
    }

    fn blank(&self, i: usize) -> bool {
        matches!(self.kind(i), Kind::Whitespace | Kind::Comment)
    }

    /// Next index at the same nesting level.
    fn after(&self, i: usize) -> usize {
        match self.kind(i) {
            Kind::Open(_) | Kind::Function(_) => self.pair[i] + 1,
            _ => i + 1,
        }
    }

    fn trim(&self, r: Range<usize>) -> Range<usize> {
        let (mut a, mut b) = (r.start, r.end);
        while a < b && self.blank(a) {
            a += 1;
        }
        while b > a && self.blank(b - 1) {
            b -= 1;
        }
        a..b
    }

    /// Span of a token range; `at` anchors an empty range.
    fn span(&self, r: &Range<usize>, at: usize) -> Span {
        if r.is_empty() {
            let p = self.tokens.get(at).map_or(0, |t| t.span.start);
            return Span::new(p, p);
        }
        Span::new(
            self.tokens[r.start].span.start,
            self.tokens[r.end - 1].span.end,
        )
    }

    fn items(&mut self, r: Range<usize>, context: Context) -> Vec<Item> {
        let mut out = Vec::new();
        let mut i = r.start;
        while i < r.end {
            match self.kind(i) {
                Kind::Whitespace | Kind::Comment => i += 1,
                Kind::Semicolon if context == Context::Block => i += 1,
                Kind::HtmlComment if context == Context::Top => i += 1,
                Kind::AtKeyword(name) => {
                    let name = name.to_ascii_lowercase();
                    i = self.at_rule(name, i, r.end, context, &mut out);
                }
                _ => {
                    let block = context == Context::Block;
                    i = match block.then(|| self.declaration(i, r.end)).flatten() {
                        Some((d, next)) => {
                            out.push(Item::Declaration(d));
                            next
                        }
                        None => self.style_rule(i, r.end, !block, &mut out),
                    };
                }
            }
        }
        out
    }

    fn at_rule(
        &mut self,
        name: String,
        start: usize,
        end: usize,
        context: Context,
        out: &mut Vec<Item>,
    ) -> usize {
        let mut i = start + 1;
        while i < end && !matches!(self.kind(i), Kind::Semicolon | Kind::Open('{')) {
            i = self.after(i);
        }
        let prelude_tokens = self.trim(start + 1..i);
        let prelude = self.span(&prelude_tokens, start);
        let name_span = self.tokens[start].span;
        let (body, items, next) = if i < end && *self.kind(i) == Kind::Open('{') {
            let close = self.pair[i];
            let body = Span::new(self.tokens[i].span.end, self.tokens[close].span.start);
            let inner = match context {
                Context::Top | Context::Rules if GROUPS.contains(&name.as_str()) => Context::Rules,
                _ => Context::Block,
            };
            (Some(body), self.items(i + 1..close, inner), close + 1)
        } else {
            (None, Vec::new(), (i + 1).min(end))
        };
        let span = Span::new(name_span.start, self.tokens[next - 1].span.end);
        out.push(Item::At(AtRule {
            name,
            name_span,
            prelude,
            prelude_tokens,
            body,
            items,
            span,
        }));
        next
    }

    /// `None` when the tokens are not a declaration and should be tried as a
    /// nested rule, following css-syntax-3 "consume a block's contents".
    fn declaration(&self, start: usize, end: usize) -> Option<(Declaration, usize)> {
        let Kind::Ident(raw) = self.kind(start) else {
            return None;
        };
        let custom = raw.starts_with("--");
        let mut i = start + 1;
        while i < end && self.blank(i) {
            i += 1;
        }
        if i >= end || *self.kind(i) != Kind::Colon {
            return None;
        }
        let first = i + 1;
        i = first;
        while i < end && *self.kind(i) != Kind::Semicolon {
            if !custom && *self.kind(i) == Kind::Open('{') {
                return None;
            }
            i = self.after(i);
        }
        let mut value = self.trim(first..i);
        let mut important = false;
        // `! important`, whitespace and comments allowed in between.
        if let Some(last) = value.end.checked_sub(1).filter(|l| *l > value.start)
            && matches!(self.kind(last), Kind::Ident(s) if s.eq_ignore_ascii_case("important"))
        {
            let before = self.trim(value.start..last);
            if before.end > before.start && *self.kind(before.end - 1) == Kind::Delim('!') {
                important = true;
                value = self.trim(value.start..before.end - 1);
            }
        }
        let next = if i < end { i + 1 } else { i };
        let last = self.trim(start..next);
        Some((
            Declaration {
                name: if custom {
                    raw.clone()
                } else {
                    raw.to_ascii_lowercase()
                },
                name_span: self.tokens[start].span,
                value: self.span(&value, first.min(self.tokens.len() - 1)),
                value_tokens: value,
                important,
                span: self.span(&last, start),
            },
            next,
        ))
    }

    fn style_rule(&mut self, start: usize, end: usize, rules: bool, out: &mut Vec<Item>) -> usize {
        let mut i = start;
        while i < end && *self.kind(i) != Kind::Open('{') {
            // See `Context`.
            if !rules && *self.kind(i) == Kind::Semicolon {
                let span = Span::new(self.tokens[start].span.start, self.tokens[i].span.end);
                let reason = "expected a declaration or a nested rule";
                out.push(Item::Invalid(Invalid { span, reason }));
                return i + 1;
            }
            i = self.after(i);
        }
        if i >= end {
            let span = self.span(&self.trim(start..end), start);
            let reason = if rules {
                "expected `{`"
            } else {
                "expected `:` or `{`"
            };
            out.push(Item::Invalid(Invalid { span, reason }));
            return end;
        }
        let close = self.pair[i];
        let prelude_tokens = self.trim(start..i);
        out.push(Item::Style(StyleRule {
            prelude: self.span(&prelude_tokens, start),
            prelude_tokens,
            body: Span::new(self.tokens[i].span.end, self.tokens[close].span.start),
            items: self.items(i + 1..close, Context::Block),
            span: Span::new(self.tokens[start].span.start, self.tokens[close].span.end),
        }));
        close + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(src: &str, items: &[Item]) -> String {
        items
            .iter()
            .map(|i| match i {
                Item::Declaration(d) => format!(
                    "{}={}{};",
                    d.name,
                    d.value.of(src),
                    if d.important { "!" } else { "" }
                ),
                Item::Style(r) => format!("[{}]{{{}}}", r.prelude.of(src), show(src, &r.items)),
                Item::At(r) => format!(
                    "@{}({}){{{}}}",
                    r.name,
                    r.prelude.of(src),
                    show(src, &r.items)
                ),
                Item::Invalid(i) => format!("<bad {}>", i.span.of(src)),
            })
            .collect()
    }
    fn p(src: &str) -> String {
        show(src, &parse(src).items)
    }

    #[test]
    fn structure() {
        assert_eq!(
            p("@import 'x'; .a, .b > c { COLOR : red ! important; --X: {a:b}; &:hover{x:y} }"),
            "@import('x'){}[.a, .b > c]{color=red!;--X={a:b};[&:hover]{x=y;}}"
        );
        assert_eq!(
            p("@media (width > 1px) { a { b: c } }"),
            "@media((width > 1px)){[a]{b=c;}}"
        );
    }

    #[test]
    fn declaration_or_nested_rule() {
        assert_eq!(p("a { b:hover { c: d } e: f }"), "[a]{[b:hover]{c=d;}e=f;}");
        assert_eq!(
            p("a { b: url(x;y{z) ; c: \"};\" }"),
            "[a]{b=url(x;y{z);c=\"};\";}"
        );
    }

    #[test]
    fn recovery_and_unclosed_blocks() {
        assert_eq!(p("a { oops; b: c }"), "[a]{<bad oops;>b=c;}");
        assert_eq!(p("a { b: c"), "[a]{b=c;}");
        assert_eq!(parse("a { b: c").unclosed.len(), 1);
        assert!(parse("a { b: c }").unclosed.is_empty());
        assert_eq!(p("a { b: }"), "[a]{b=;}");
        assert_eq!(p("junk"), "<bad junk>");
        assert_eq!(p(""), "");
    }

    #[test]
    fn stray_tokens_between_rules() {
        assert_eq!(p("; a { b: c }"), "[; a]{b=c;}");
        assert_eq!(p("a{} ; @media x { a{} }"), "[a]{}[; @media x]{[a]{}}");
        assert_eq!(
            p("@layer { a@x; b { } c: d; e { } }"),
            "@layer(){[a@x; b]{}[c: d; e]{}}"
        );
        // Not so inside a style rule.
        assert_eq!(
            p("a { @media x { b: c; ; d {} } }"),
            "[a]{@media(x){b=c;[d]{}}}"
        );
        assert_eq!(p("<!-- @import 'x'; --> a{}"), "@import('x'){}[a]{}");
        assert_eq!(p("@layer { <!-- a{} }"), "@layer(){[<!-- a]{}}");
    }

    #[test]
    fn scopes_have_declarations() {
        assert_eq!(
            p("@scope (.p) { ; color: red; .c { top: 0 } left: 0 }"),
            "@scope((.p)){color=red;[.c]{top=0;}left=0;}"
        );
        assert_eq!(
            p("@scope (.p) { color: red .c { top: 0 } }"),
            "@scope((.p)){[color: red .c]{top=0;}}"
        );
    }

    #[test]
    fn deep_nesting_is_cut_off_not_overflowed() {
        let src = format!("a{{b:{}{}}}", "(".repeat(50_000), ")".repeat(50_000));
        assert!(!parse(&src).too_deep.is_empty());
        let src = "a{".repeat(50_000);
        assert!(!parse(&src).too_deep.is_empty());
    }
}
