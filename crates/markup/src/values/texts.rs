//! The strings of a script, for whoever looks for names in them.

use super::Values;
use super::lexer::Kind;
use ubis_syntax::Span;

/// A string, or a part of a template between its expressions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    /// Without quotes.
    pub span: Span,
    /// Something else is joined to its start, or to its end.
    pub before: bool,
    pub after: bool,
    /// What it is an argument of: `classList.add`
    pub call: String,
}

impl Values<'_> {
    /// Not the addresses of modules.
    pub fn texts(&self, file: usize) -> Vec<Text> {
        let Some(code) = self.code(file) else {
            return Vec::new();
        };
        let t = self.tokens(file, &code);
        let mut out = Vec::new();
        for (i, token) in t.all().iter().enumerate() {
            let (span, before, after) = match token.kind {
                Kind::Text => {
                    let whole = Span::new(token.start, token.end);
                    let quote = whole.of(t.src).chars().next().unwrap_or(' ');
                    let inside = whole.of(t.src)[quote.len_utf8()..].strip_suffix(quote);
                    let Some(inside) = inside else { continue };
                    let start = token.start + quote.len_utf8();
                    let span = Span::new(start, start + inside.len());
                    (span, t.before(i, 1) == "+", t.text(i + 1) == "+")
                }
                Kind::Chunk => {
                    let span = Span::new(token.start, token.end);
                    (span, t.before(i, 1) == "}", t.text(i + 1) == "${")
                }
                _ => continue,
            };
            let mut open = code.around(i);
            if let Some(o) = open.filter(|o| t.text(*o) == "`") {
                open = code.around(o);
            }
            let call = open.filter(|o| t.text(*o) == "(").map(|o| {
                let name = t.before(o, 1);
                match t.before(o, 2) {
                    "." | "?." => format!("{}.{name}", t.before(o, 3)),
                    _ => name.to_string(),
                }
            });
            let call = call.unwrap_or_default();
            let module = matches!(t.before(i, 1), "from" | "import")
                || matches!(call.as_str(), "require" | "import");
            if !module {
                out.push(Text {
                    span,
                    before,
                    after,
                    call,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_analysis::Source;

    #[test]
    fn strings_and_what_is_around_them() {
        let text = "import x from './a'; el.classList.add('b', \"c\"); f(`d ${e} g`); h = 'i-' + j;\n\
                    const k = { 'l': require('m') }";
        let files = [Source {
            path: "a.js".into(),
            text: text.into(),
        }];
        let show = |t: &Text| {
            let mark = |on: bool| if on { "~" } else { "" };
            let (a, b) = (mark(t.before), mark(t.after));
            format!("{}|{a}{}{b}", t.call, t.span.of(text))
        };
        let found: Vec<_> = Values::new(&files).texts(0).iter().map(show).collect();
        let want = [
            "classList.add|b",
            "classList.add|c",
            "f|d ~",
            "f|~ g",
            "|i-~",
            "|l",
        ];
        assert_eq!(found, want);
    }
}
