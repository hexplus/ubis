//! Tokens of scripts, and expressions made of them.

use ubis_syntax::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Word,
    /// With its quotes.
    Text,
    Number,
    /// Text of a template between its expressions.
    Chunk,
    Regex,
    Op,
    /// `(`, `[`, `{`, `` ` `` and `${`.
    Open,
    Close,
}

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub(super) kind: Kind,
    pub(super) start: usize,
    pub(super) end: usize,
    /// There is a line break before it.
    pub(super) line: bool,
}

const OPS: [&str; 32] = [
    "...", "===", "!==", "**=", "<<=", ">>=", "&&=", "||=", "??=", "=>", "==", "!=", "<=", ">=",
    "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "**", "<<",
    ">>", "=",
];

pub(super) struct Lexer<'a> {
    src: &'a str,
    at: usize,
    /// Open brackets; `` ` `` is on top inside the text of a template, and `$`
    /// is one of its expressions.
    open: Vec<u8>,
    last: Option<Token>,
    pub(super) comments: Vec<Span>,
    /// Text that cannot be a script, such as an apostrophe between tags.
    pub(super) broken: bool,
}

impl<'a> Lexer<'a> {
    pub(super) fn new(src: &'a str, at: usize) -> Self {
        Lexer {
            src,
            at,
            open: Vec::new(),
            last: None,
            comments: Vec::new(),
            broken: false,
        }
    }

    /// Is this quote part of a word between tags, as in `<b>Don't</b>`? No string
    /// can stand right after a name.
    fn apostrophe(&self) -> bool {
        let own = |t: Token| {
            let keyword = [
                "return",
                "case",
                "typeof",
                "in",
                "of",
                "from",
                "import",
                "export",
                "else",
                "default",
                "await",
                "yield",
                "throw",
                "new",
                "delete",
                "void",
                "do",
                "extends",
                "instanceof",
                "as",
            ];
            t.kind == Kind::Word && t.end == self.at && !keyword.contains(&self.text(t))
        };
        self.last.is_some_and(own)
    }

    pub(super) fn text(&self, t: Token) -> &'a str {
        &self.src[t.start..t.end]
    }

    pub(super) fn next(&mut self) -> Option<Token> {
        let b = self.src.as_bytes();
        let from = self.at;
        if self.open.last() == Some(&b'`') {
            let start = self.at;
            while let Some(c) = b.get(self.at) {
                match c {
                    b'\\' => self.at += 1,
                    b'`' => break,
                    b'$' if b.get(self.at + 1) == Some(&b'{') => break,
                    _ => {}
                }
                self.at += 1;
            }
            self.at = self.at.min(b.len());
            if self.at > start {
                return self.token(Kind::Chunk, start, from);
            }
            return match b.get(self.at)? {
                b'`' => {
                    self.open.pop();
                    self.at += 1;
                    self.token(Kind::Close, start, from)
                }
                _ => {
                    self.open.push(b'$');
                    self.at += 2;
                    self.token(Kind::Open, start, from)
                }
            };
        }
        self.skip();
        let start = self.at;
        let c = self.src[start..].chars().next()?;
        let run = |i: usize, f: fn(char) -> bool| {
            self.src[i..].find(|c| !f(c)).map_or(b.len(), |p| i + p)
        };
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        let kind = match c {
            '0'..='9' => {
                self.at = run(start, |c| c.is_alphanumeric() || c == '_' || c == '.');
                Kind::Number
            }
            c if word(c) || c == '#' => {
                let rest = start + c.len_utf8();
                self.at = run(rest, |c| c.is_alphanumeric() || c == '_' || c == '$');
                Kind::Word
            }
            '\'' if self.apostrophe() => {
                self.at += 1;
                Kind::Op
            }
            '"' | '\'' => match self.string(c as u8) {
                Some(end) => {
                    self.at = end;
                    Kind::Text
                }
                None => {
                    self.broken = true;
                    self.at += 1;
                    Kind::Op
                }
            },
            '`' | '(' | '[' | '{' => {
                self.open.push(c as u8);
                self.at += 1;
                Kind::Open
            }
            ')' | ']' | '}' => {
                self.at += 1;
                let want = if c == ')' {
                    b"(("
                } else if c == ']' {
                    b"[["
                } else {
                    b"{$"
                };
                // Brackets in a text on the page need not match.
                let inner = self.open.iter().rposition(|o| matches!(o, b'$' | b'`'));
                match self.open.iter().rposition(|o| want.contains(o)) {
                    Some(p) if inner.is_none_or(|i| i <= p) => {
                        self.broken |= p + 1 != self.open.len();
                        self.open.truncate(p);
                    }
                    _ => self.broken = true,
                }
                Kind::Close
            }
            '/' if self.starts_regex() => match self.regex() {
                Some(end) => {
                    self.at = end;
                    Kind::Regex
                }
                None => {
                    self.at += 1;
                    Kind::Op
                }
            },
            c => {
                let rest = &self.src[start..];
                let op = OPS.iter().find(|o| rest.starts_with(**o));
                // `a?.5:b`
                let digit = rest.as_bytes().get(2).is_some_and(u8::is_ascii_digit);
                self.at += match op {
                    Some(&"?.") if digit => 1,
                    Some(o) => o.len(),
                    None => c.len_utf8(),
                };
                Kind::Op
            }
        };
        self.token(kind, start, from)
    }

    fn token(&mut self, kind: Kind, start: usize, from: usize) -> Option<Token> {
        let token = Token {
            kind,
            start,
            end: self.at,
            line: self.src[from..start].contains('\n'),
        };
        self.last = Some(token);
        Some(token)
    }

    /// Spaces and comments.
    fn skip(&mut self) {
        let src = self.src;
        loop {
            let rest = &src[self.at..];
            self.at += rest.len() - rest.trim_start().len();
            let rest = &src[self.at..];
            // Not in `<a>http://…</a>`.
            let address = src[..self.at].ends_with(':');
            let len = if rest.starts_with("/*") {
                match rest.find("*/") {
                    Some(p) => p + 2,
                    None => {
                        self.broken = true;
                        rest.len()
                    }
                }
            } else if rest.starts_with("//") && !address {
                rest.find('\n').unwrap_or(rest.len())
            } else {
                return;
            };
            self.comments.push(Span::new(self.at, self.at + len));
            self.at += len;
        }
    }

    fn string(&self, quote: u8) -> Option<usize> {
        let b = self.src.as_bytes();
        let mut i = self.at + 1;
        loop {
            match *b.get(i)? {
                b'\n' => return None,
                b'\\' => i += 1,
                c if c == quote => return Some(i + 1),
                _ => {}
            }
            i += 1;
        }
    }

    fn starts_regex(&self) -> bool {
        let Some(last) = self.last else { return true };
        match last.kind {
            Kind::Op => self.text(last) != "<", // `</b>`
            Kind::Open => true,
            Kind::Word => ["return", "typeof", "case", "in", "of"].contains(&self.text(last)),
            _ => false,
        }
    }

    fn regex(&self) -> Option<usize> {
        let b = self.src.as_bytes();
        let mut set = false;
        let mut i = self.at + 1;
        loop {
            match *b.get(i)? {
                b'\n' => return None,
                b'\\' => i += 1,
                b'[' => set = true,
                b']' => set = false,
                b'/' if !set => return Some(i + 1),
                _ => {}
            }
            i += 1;
        }
    }
}

/// Longer expressions are not worth reading.
pub(super) const MAX_LENGTH: usize = 1 << 13;
const MAX_NESTING: usize = 40;

/// The bracket at `open` and everything up to the one that closes it.
pub(super) fn group(src: &str, open: usize) -> Option<Vec<Token>> {
    let mut lexer = Lexer::new(src, open);
    let mut out = Vec::new();
    loop {
        out.push(lexer.next().filter(|t| t.end - open < MAX_LENGTH)?);
        if lexer.broken || lexer.open.len() > MAX_NESTING {
            return None;
        }
        if lexer.open.is_empty() {
            // Broken code can have something else here than a bracket.
            return (out[0].kind == Kind::Open).then_some(out);
        }
    }
}

/// The expression that starts here, up to the end of the statement, argument or
/// property.
pub(super) fn expression(src: &str, start: usize) -> Option<Vec<Token>> {
    let mut lexer = Lexer::new(src, start);
    let mut out: Vec<Token> = Vec::new();
    loop {
        let top = lexer.open.is_empty();
        let Some(t) = lexer.next() else {
            return (top && !lexer.broken).then_some(out);
        };
        let text = lexer.text(t);
        if top && (t.kind == Kind::Close || matches!(text, ";" | ",")) {
            return Some(out);
        }
        let ends = |l: &Token| match l.kind {
            Kind::Op | Kind::Open => matches!(&src[l.start..l.end], "++" | "--"),
            Kind::Word => !UNFINISHED.contains(&&src[l.start..l.end]),
            _ => true,
        };
        if top && t.line && out.last().is_some_and(ends) {
            let goes_on = match t.kind {
                Kind::Word => ["in", "instanceof", "as", "satisfies"].contains(&text),
                Kind::Op => !matches!(text, "!" | "++" | "--" | "~" | "@"),
                Kind::Open => text != "{",
                _ => false,
            };
            if !goes_on {
                return Some(out);
            }
        }
        if lexer.broken || lexer.open.len() > MAX_NESTING || t.end - start > MAX_LENGTH {
            return None;
        }
        out.push(t);
    }
}

/// Words after which an expression has to follow.
pub(super) const UNFINISHED: [&str; 10] = [
    "return",
    "typeof",
    "in",
    "instanceof",
    "as",
    "satisfies",
    "new",
    "await",
    "void",
    "delete",
];

/// The block of the function whose parameters start at `open`.
pub(super) fn block_after(src: &str, open: usize) -> Option<usize> {
    let mut lexer = Lexer::new(src, group(src, open)?.last()?.end);
    let mut last = lexer.next()?;
    if lexer.text(last) == "{" {
        return Some(last.start);
    }
    if lexer.text(last) != ":" {
        return None;
    }
    // The type of the result, if it is a simple one.
    for _ in 0..40 {
        let t = lexer.next()?;
        match lexer.text(t) {
            "{" if matches!(last.kind, Kind::Word | Kind::Text) || lexer.text(last) == ">" => {
                return Some(t.start);
            }
            "|" | "." | "<" | ">" | "[" | "]" => {}
            _ if matches!(t.kind, Kind::Word | Kind::Text) => {}
            _ => return None,
        }
        last = t;
    }
    None
}

/// The bracket that closes the one at `open`.
pub(super) fn close(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, t) in tokens.iter().enumerate().skip(open).take(MAX_LENGTH) {
        match t.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(i);
        }
    }
    None
}

/// Tokens that are not in brackets, the opening ones included.
pub(super) fn top(tokens: &[Token]) -> Vec<usize> {
    let mut depth = 0;
    let mut out = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        if t.kind == Kind::Close {
            depth -= 1;
        }
        if depth == 0 && t.kind != Kind::Close {
            out.push(i);
        }
        if t.kind == Kind::Open {
            depth += 1;
        }
    }
    out
}
