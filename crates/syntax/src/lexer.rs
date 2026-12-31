use crate::Span;
use cssparser::{ParseError, Parser, Token as Css};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Whitespace,
    Comment,
    Ident(String),
    AtKeyword(String),
    /// `#x`; the flag says whether it can be an ID selector.
    Hash(String, bool),
    String(String),
    /// Unquoted `url(...)`.
    Url(String),
    Number(f64),
    Percentage,
    Dimension(f64, String),
    Delim(char),
    Colon,
    Semicolon,
    Comma,
    /// `name(`; closed by a matching [`Kind::Close`].
    Function(String),
    /// `(`, `[` or `{`.
    Open(char),
    /// `)`, `]` or `}`. Zero-width when the source ended first.
    Close(char),
    /// `<!--` or `-->`, which browsers skip between top-level rules.
    HtmlComment,
    /// Bad string/URL, stray closing bracket.
    Bad,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: Kind,
    pub span: Span,
}

#[derive(Clone, Debug, Default)]
pub struct Lexed {
    pub tokens: Vec<Token>,
    /// Blocks, strings, comments, URLs and escapes that the end of the source
    /// cut off. Whatever is written after them would become part of them.
    pub unclosed: Vec<Span>,
    /// Blocks nested deeper than the limit; their contents were skipped.
    pub too_deep: Vec<Span>,
}

/// Nesting limit; protects every recursive consumer of the token tree.
const MAX_DEPTH: usize = 64;

pub fn lex(src: &str) -> Lexed {
    let mut parser = Parser::new(src);
    parser.set_nested_block_limit((MAX_DEPTH + 8) as u8);
    let mut out = Lexed::default();
    run(src, &mut parser, &mut out, 0);
    out
}

fn run(src: &str, p: &mut Parser, out: &mut Lexed, depth: usize) {
    loop {
        let start = p.position().byte_index();
        let Ok(tok) = p.next_including_whitespace_and_comments() else {
            return;
        };
        let kind = match tok {
            Css::WhiteSpace(_) => Kind::Whitespace,
            Css::Comment(_) => Kind::Comment,
            Css::Ident(s) => Kind::Ident(s.to_string()),
            Css::AtKeyword(s) => Kind::AtKeyword(s.to_string()),
            Css::Hash(s) => Kind::Hash(s.to_string(), false),
            Css::IDHash(s) => Kind::Hash(s.to_string(), true),
            Css::QuotedString(s) => Kind::String(s.to_string()),
            Css::UnquotedUrl(s) => Kind::Url(s.to_string()),
            Css::Number { value, .. } => Kind::Number(f64::from(*value)),
            Css::Percentage { .. } => Kind::Percentage,
            Css::Dimension { value, unit, .. } => {
                Kind::Dimension(f64::from(*value), unit.to_string())
            }
            Css::Delim(c) => Kind::Delim(*c),
            Css::Colon => Kind::Colon,
            Css::Semicolon => Kind::Semicolon,
            Css::Comma => Kind::Comma,
            Css::Function(s) => Kind::Function(s.to_string()),
            Css::ParenthesisBlock => Kind::Open('('),
            Css::SquareBracketBlock => Kind::Open('['),
            Css::CurlyBracketBlock => Kind::Open('{'),
            Css::BadUrl(_)
            | Css::BadString(_)
            | Css::CloseParenthesis
            | Css::CloseSquareBracket
            | Css::CloseCurlyBracket => Kind::Bad,
            Css::CDO | Css::CDC => Kind::HtmlComment,
            _ => Kind::Other,
        };
        let close = match &kind {
            Kind::Function(_) | Kind::Open('(') => Some(')'),
            Kind::Open('[') => Some(']'),
            Kind::Open(_) => Some('}'),
            _ => None,
        };
        let span = Span::new(start, p.position().byte_index());
        if span.end == src.len() && cut_off(&kind, span.of(src)) {
            out.unclosed.push(span);
        }
        out.tokens.push(Token { kind, span });
        let Some(close) = close else { continue };

        let mut inner_end = span.end;
        let _ = p.parse_nested_block(|p| -> Result<(), ParseError<()>> {
            if depth < MAX_DEPTH {
                run(src, p, out, depth + 1);
            } else {
                out.too_deep.push(span);
                while p.next_including_whitespace_and_comments().is_ok() {}
            }
            inner_end = p.position().byte_index();
            Ok(())
        });
        let end = p.position().byte_index();
        if !src[inner_end..end].ends_with(close) {
            out.unclosed.push(span);
        }
        out.tokens.push(Token {
            kind: Kind::Close(close),
            span: Span::new(inner_end, end),
        });
    }
}

/// Is this last token of the source missing its end?
fn cut_off(kind: &Kind, text: &str) -> bool {
    // Whether what precedes the last `n` bytes ends in an open escape.
    let escaped = |n: usize| {
        let head = &text.as_bytes()[..text.len() - n];
        head.iter().rev().take_while(|b| **b == b'\\').count() % 2 == 1
    };
    match kind {
        Kind::Comment => text.len() < 4 || !text.ends_with("*/"),
        Kind::String(_) => text.len() < 2 || !text.ends_with(&text[..1]) || escaped(1),
        Kind::Url(_) => !text.ends_with(')') || escaped(1),
        Kind::Open(_) | Kind::Function(_) => false,
        _ => escaped(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_what_the_end_cuts_off() {
        for (src, unclosed) in [
            ("'a'", false),
            ("'a\\\\'", false),
            ("'a", true),
            ("'", true),
            ("'a\\'", true),
            ("/* a */", false),
            ("/*/", true),
            ("/* a", true),
            ("url(a)", false),
            ("url(a", true),
            ("url(a\\)", true),
            ("a\\", true),
            ("a\\\\", false),
            ("a\\ ", false),
            ("a { b: 'c", true),
        ] {
            assert_eq!(!lex(src).unclosed.is_empty(), unclosed, "{src}");
        }
    }
}
