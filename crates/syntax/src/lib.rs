//! Source text to syntax tree. Tokenizing is `cssparser`'s job; this crate
//! adds byte spans, a structure tree that keeps everything it does not
//! understand, and conversion of selectors and media queries to the kernel.

mod lexer;
mod media;
pub mod selector;
mod tree;

pub use lexer::{Kind, Lexed, Token, lex};
pub use media::{Environment, evaluate, evaluate_container, evaluate_supports, parse_condition};
pub use tree::{AtRule, Declaration, Invalid, Item, Sheet, StyleRule, parse};

/// Byte range into the source text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Span { start, end }
    }
    pub fn of(self, src: &str) -> &str {
        &src[self.start..self.end]
    }
}

/// Byte offset to 1-based line and column, for messages.
#[derive(Clone, Debug)]
pub struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    pub fn new(src: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(
            src.bytes()
                .enumerate()
                .filter(|(_, b)| *b == b'\n')
                .map(|(i, _)| i + 1),
        );
        LineIndex { starts }
    }

    /// Line and column, both 1-based; the column counts UTF-16 units, which
    /// is what editors and source maps use.
    pub fn locate(&self, src: &str, offset: usize) -> (usize, usize) {
        let line = self.starts.partition_point(|s| *s <= offset) - 1;
        let col = src[self.starts[line]..offset].encode_utf16().count();
        (line + 1, col + 1)
    }
}

/// As [`LineIndex::locate`], for a single position.
pub fn locate(src: &str, offset: usize) -> (usize, usize) {
    let before = &src.as_bytes()[..offset];
    let line = before.iter().filter(|b| **b == b'\n').count();
    let start = before
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |p| p + 1);
    let col = src[start..offset].encode_utf16().count();
    (line + 1, col + 1)
}

/// Collapse whitespace and comments to single spaces, outside strings.
/// Used wherever two pieces of source are compared for being "the same".
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for t in &lex(text).tokens {
        match t.kind {
            Kind::Whitespace => gap = true,
            // A comment separates tokens but adds no whitespace of its own.
            Kind::Comment => {
                if !out.is_empty() && !gap {
                    out.push_str("/**/");
                }
            }
            _ => {
                if gap && !out.is_empty() {
                    out.push(' ');
                }
                gap = false;
                out.push_str(t.span.of(text));
            }
        }
    }
    out
}
