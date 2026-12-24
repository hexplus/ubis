//! Where a file has code, and its tokens.
//!
//! A script is code from its first letter to its last. In other files only
//! parts of it are: scripts, and what stands in the attributes and braces that
//! the framework evaluates. All names in a file share one scope here, which can
//! only find more meanings than there are.

use super::lexer::*;
use crate::markup::{Given, attributes, braces, script};
use std::collections::HashMap;
use ubis_analysis::Source;
use ubis_syntax::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Language {
    Script,
    Vue,
    Svelte,
    Astro,
    Html,
}

pub(super) fn language(f: &Source) -> Option<Language> {
    let ends = |e: &str| f.path.ends_with(e);
    Some(match () {
        () if script(f) => Language::Script,
        () if ends(".vue") => Language::Vue,
        () if ends(".svelte") => Language::Svelte,
        () if ends(".astro") => Language::Astro,
        () if ends(".html") || ends(".htm") => Language::Html,
        () => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Head {
    Code,
    /// Something is assigned to what stands here.
    Writes,
    /// Its names get a value that is not written here.
    Unknown,
    /// `tones as tone, i (key)`
    Each,
    /// `tone in tones`
    For,
    /// `name = value`
    Constant,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Region {
    pub span: Span,
    pub head: Head,
    /// In the markup, not in a script.
    pub template: bool,
    /// The attribute whose value it is, and its tag.
    pub attr: Option<(Span, usize)>,
}

/// A tag in the markup of a component.
#[derive(Clone, Copy, Debug)]
pub(super) struct Used {
    pub name: Span,
}

/// What a name in a pattern gets its value from.
#[derive(Clone, Copy, Debug)]
pub(super) enum Root {
    Value(usize),
    Each(usize),
    Index(usize),
    Unknown,
}

pub(super) struct File {
    pub language: Language,
    pub tokens: Vec<Token>,
    pub comments: Vec<Span>,
    /// In order; they do not overlap.
    pub regions: Vec<Region>,
    pub tags: Vec<Used>,
    /// The bracket around each token, or `NONE`.
    around: Vec<usize>,
    /// The other bracket of each one that has one, or `NONE`.
    closing: Vec<usize>,
    /// Names and brackets that a template declares, by token.
    pub roots: HashMap<usize, Root>,
    /// Has imports or exports, so that its names are its own.
    pub module: bool,
    /// Places of each word in the text.
    words: HashMap<String, Vec<usize>>,
    /// Something in it could not be understood at all.
    pub broken: bool,
}

const NONE: usize = usize::MAX;

pub(super) fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The words of a text, and where they start.
pub(super) fn all_words(src: &str) -> impl Iterator<Item = (usize, &str)> {
    src.split(|c| !word_char(c))
        .filter(|w| !w.is_empty())
        .map(|w| (w.as_ptr() as usize - src.as_ptr() as usize, w))
}

impl File {
    pub fn new(source: &Source, language: Language) -> File {
        let src = source.text.as_str();
        let mut out = File {
            language,
            tokens: Vec::new(),
            comments: Vec::new(),
            regions: Vec::new(),
            tags: Vec::new(),
            around: Vec::new(),
            closing: Vec::new(),
            roots: HashMap::new(),
            module: true,
            words: HashMap::new(),
            broken: false,
        };
        let whole = |a: usize, b: usize| Region {
            span: Span::new(a, b),
            head: Head::Code,
            template: false,
            attr: None,
        };
        match language {
            Language::Script => out.regions.push(whole(0, src.len())),
            Language::Astro => astro(src, &mut out, whole),
            _ => out.broken = markup(src, language, &mut out, whole).is_none(),
        }
        for (i, w) in all_words(src) {
            match out.words.get_mut(w) {
                Some(list) => list.push(i),
                None => {
                    out.words.insert(w.to_string(), vec![i]);
                }
            }
        }
        for i in 0..out.regions.len() {
            out.lex(src, i);
        }
        let text = |t: &Token| &src[t.start..t.end];
        let module = |t: &Token| t.kind == Kind::Word && ["import", "export"].contains(&text(t));
        out.module = match language {
            Language::Html => false,
            Language::Script => out.tokens.iter().any(module),
            _ => true,
        };
        out
    }

    fn lex(&mut self, src: &str, index: usize) {
        let region = self.regions[index];
        if index > 0 {
            // Keeps the tokens of two regions apart.
            let at = region.span.start.saturating_sub(1);
            self.push(Token {
                kind: Kind::Op,
                start: at,
                end: at,
                line: true,
            });
        }
        let from = self.tokens.len();
        let mut lexer = Lexer::new(&src[..region.span.end], region.span.start);
        let mut stack: Vec<usize> = Vec::new();
        while let Some(t) = lexer.next() {
            let at = self.tokens.len();
            if t.kind == Kind::Close
                && let Some(open) = stack.pop()
            {
                self.closing[open] = at;
                self.push(t);
                self.closing[at] = open;
            } else {
                self.push(t);
            }
            self.around[at] = stack.last().copied().unwrap_or(NONE);
            if t.kind == Kind::Open {
                stack.push(at);
            }
        }
        self.comments.append(&mut lexer.comments);
        let markup = region.template && self.language != Language::Astro;
        self.broken |= markup && lexer.broken;
        self.declare(src, from, region);
    }

    fn push(&mut self, t: Token) {
        self.tokens.push(t);
        self.around.push(NONE);
        self.closing.push(NONE);
    }

    /// Names that a block or an attribute declares.
    fn declare(&mut self, src: &str, from: usize, region: Region) {
        let end = self.tokens.len();
        let text = |i: usize| match self.tokens.get(i) {
            Some(t) if i < end && t.kind != Kind::Text => &src[t.start..t.end],
            _ => "",
        };
        let outside: Vec<usize> = (from..end)
            .filter(|i| self.around[*i] == NONE && self.tokens[*i].kind != Kind::Close)
            .collect();
        let start = |i: usize| self.tokens.get(i).filter(|_| i < end).map(|t| t.start);
        let mut roots: Vec<(usize, Root)> = Vec::new();
        match region.head {
            Head::Each => {
                let Some(at) = start(from) else { return };
                if let Some(k) = outside.iter().rposition(|i| text(*i) == "as") {
                    let name = outside[k] + 1;
                    roots.push((name, Root::Each(at)));
                    if outside.get(k + 2).is_some_and(|i| text(*i) == ",") {
                        roots.push((outside[k + 2] + 1, Root::Index(at)));
                    }
                } else if let Some(k) = outside.iter().position(|i| text(*i) == ",") {
                    roots.push((outside[k] + 1, Root::Index(at)));
                }
            }
            Head::For => {
                let word = |i: &&usize| matches!(text(**i), "in" | "of");
                let Some(&k) = outside.iter().find(word) else {
                    self.broken = true;
                    return;
                };
                let at = start(k + 1).unwrap_or(region.span.end);
                // `(tone, i) in tones`
                let (a, z) = match text(from) == "(" && self.closing[from] == k - 1 {
                    true => (from + 1, k - 1),
                    false => (from, k),
                };
                let depth = self.around[a];
                let mut part = a;
                let mut place = 0;
                for i in a..=z {
                    if i == z || (text(i) == "," && self.around[i] == depth) {
                        let root = if place == 0 {
                            Root::Each(at)
                        } else {
                            Root::Index(at)
                        };
                        roots.push((part, root));
                        part = i + 1;
                        place += 1;
                    }
                }
            }
            Head::Constant => {
                let equals = outside.iter().find(|i| text(**i) == "=");
                let root = equals.and_then(|e| start(e + 1));
                roots.push((from, root.map_or(Root::Unknown, Root::Value)));
            }
            _ => {}
        }
        self.roots.extend(roots);
    }

    pub fn around(&self, i: usize) -> Option<usize> {
        self.around.get(i).copied().filter(|a| *a != NONE)
    }

    /// The bracket that closes this one.
    pub fn close(&self, open: usize) -> Option<usize> {
        let close = self.closing.get(open).copied();
        close.filter(|c| *c != NONE && *c > open)
    }

    /// The bracket that this one closes.
    pub fn open(&self, close: usize) -> Option<usize> {
        self.closing.get(close).copied().filter(|o| *o < close)
    }

    /// Places of a word in the text.
    pub fn words(&self, name: &str) -> &[usize] {
        self.words.get(name).map_or(&[], Vec::as_slice)
    }

    /// The code that a place in the text belongs to.
    pub fn region(&self, at: usize) -> Option<&Region> {
        let after = self.regions.partition_point(|r| r.span.start <= at);
        let region = after.checked_sub(1).map(|r| &self.regions[r])?;
        (at <= region.span.end).then_some(region)
    }

    /// The token that starts at this place.
    pub fn token_at(&self, at: usize) -> Option<usize> {
        let i = self.tokens.partition_point(|t| t.start < at);
        // Not the one that keeps regions apart.
        (i..self.tokens.len())
            .take(2)
            .find(|i| self.tokens[*i].start == at && self.tokens[*i].end > at)
    }
}

/// What is between the lines of `---` is a script, and the rest is read like
/// JSX, except for styles.
fn astro(src: &str, out: &mut File, whole: impl Fn(usize, usize) -> Region) {
    let mut at = 0;
    let head = src.len() - src.trim_start().len();
    if src[head..].starts_with("---") {
        let from = head + 3;
        let end = src[from..].find("\n---").map(|p| from + p + 1);
        let end = end.unwrap_or(src.len());
        out.regions.push(whole(from, end));
        at = (end + 3).min(src.len());
    }
    let template = |a: usize, b: usize| Region {
        template: true,
        ..whole(a, b)
    };
    while at < src.len() {
        let rest = &src[at..];
        let next = [("<style", "</style"), ("<!--", "-->")]
            .iter()
            .filter_map(|(open, close)| Some((rest.find(open)?, *close)))
            .min();
        let Some((start, close)) = next else {
            out.regions.push(template(at, src.len()));
            return;
        };
        if start > 0 {
            out.regions.push(template(at, at + start));
        }
        let end = rest[start..].find(close).map(|p| start + p + close.len());
        at += end.unwrap_or(rest.len());
    }
}

/// The code in the markup of a file. `None` when it cannot be read.
fn markup(
    src: &str,
    language: Language,
    out: &mut File,
    whole: impl Fn(usize, usize) -> Region,
) -> Option<()> {
    let b = src.as_bytes();
    let svelte = language == Language::Svelte;
    let mut i = 0;
    while i < b.len() {
        let rest = &src[i..];
        if rest.starts_with("<!--") {
            i += rest.find("-->")? + 3;
        } else if b[i] == b'<' && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            let tag = attributes(src, i + 1)?;
            let name = tag.name.of(src);
            let index = out.tags.len();
            out.tags.push(Used { name: tag.name });
            let top = ["script", "style"].contains(&name);
            let mut data = false;
            for a in &tag.attrs {
                let attr = a.name.of(src);
                let value = match a.value {
                    Given::Text(v) => v.of(src),
                    _ => "",
                };
                if top {
                    data |= attr == "type" && !["module", "text/javascript", ""].contains(&value);
                    continue;
                }
                // Another language than HTML.
                if name == "template" && attr == "lang" && value != "html" {
                    return None;
                }
                attribute(src, language, index, a.name, a.value, out)?;
            }
            i = tag.end;
            if top && !tag.closed {
                let end = src[i..].find(&format!("</{name}")).map(|p| i + p)?;
                if name == "script" && !data {
                    out.regions.push(whole(i, end));
                }
                i = end;
            }
        } else if svelte && b[i] == b'{' {
            i = block(src, i, out)?;
        } else if !svelte && rest.starts_with("{{") {
            let end = i + rest.find("}}")?;
            out.regions.push(Region {
                span: Span::new(i + 2, end),
                head: Head::Code,
                template: true,
                attr: None,
            });
            i = end + 2;
        } else {
            i += 1;
        }
    }
    Some(())
}

/// The code in an attribute.
fn attribute(
    src: &str,
    language: Language,
    tag: usize,
    name: Span,
    value: Given,
    out: &mut File,
) -> Option<()> {
    let attr = name.of(src);
    let mut push = |span: Span, head: Head| {
        out.regions.push(Region {
            span,
            head,
            template: true,
            attr: Some((name, tag)),
        });
    };
    if language == Language::Svelte {
        let declares = attr.starts_with("let:");
        let writes = attr.starts_with("bind:");
        let head = match () {
            () if declares => Head::Unknown,
            () if writes => Head::Writes,
            () => Head::Code,
        };
        match value {
            Given::Code(code) => push(code, head),
            Given::Text(text) | Given::Template(text) => {
                let mut i = text.start;
                while let Some(p) = src[i..text.end].find('{') {
                    let end = braces(&src.as_bytes()[..text.end], i + p)?;
                    push(Span::new(i + p + 1, end - 1), Head::Code);
                    i = end;
                }
            }
            // `bind:tone`, `let:tone`
            Given::Nothing if declares || writes => {
                let colon = attr.find(':')? + 1;
                push(Span::new(name.start + colon, name.end), head);
            }
            Given::Nothing => {}
        }
        return Some(());
    }
    let vue = attr.starts_with(['@', ':', '#', '.']) || attr.starts_with("v-");
    let handler = language == Language::Html && (attr.starts_with("on") || attr.starts_with("x-"));
    if !vue && !handler && attr != "slot-scope" {
        return Some(());
    }
    let text = match value {
        Given::Text(text) => text,
        // `:tone` for `:tone="tone"`
        Given::Nothing => {
            if let Some(short) = attr.strip_prefix(':') {
                let end = short.find('.').unwrap_or(short.len());
                let at = name.start + 1;
                push(Span::new(at, at + end), Head::Code);
            }
            return Some(());
        }
        _ => return None,
    };
    let slot = attr.starts_with('#') || attr.starts_with("v-slot") || attr == "slot-scope";
    let escaped = ["&quot;", "&amp;", "&#", "&lt;", "&gt;", "&apos;"];
    let head = match () {
        () if slot || escaped.iter().any(|e| text.of(src).contains(e)) => Head::Unknown,
        () if attr.starts_with("v-model") || attr.starts_with("x-model") => Head::Writes,
        () if attr == "v-for" || attr == "x-for" => Head::For,
        () => Head::Code,
    };
    push(text, head);
    Some(())
}

/// `{…}` in Svelte's markup. Returns where it ends.
fn block(src: &str, open: usize, out: &mut File) -> Option<usize> {
    // `{/each}`, which is no regular expression.
    if let Some(end) = src[open + 1..].trim_start().strip_prefix('/')
        && let Some((word, _)) = end.split_once('}')
        && ["if", "each", "await", "key", "snippet"].contains(&word.trim())
    {
        return src[open..].find('}').map(|p| open + p + 1);
    }
    let mut lexer = Lexer::new(src, open + 1);
    let mut depth = 0;
    let close = loop {
        let t = lexer.next()?;
        match lexer.text(t) {
            "}" if t.kind == Kind::Close && depth == 0 => break t.start,
            _ if t.kind == Kind::Open => depth += 1,
            _ if t.kind == Kind::Close => depth -= 1,
            _ => {}
        }
        if t.end - open > 1 << 14 {
            return None;
        }
    };
    let inner = &src[open + 1..close];
    let mut rest = inner.trim_start();
    let mut head = Head::Code;
    if rest.starts_with(['#', ':', '@']) {
        let end = rest[1..].find(|c: char| !c.is_alphabetic());
        let word = &rest[..end.map_or(rest.len(), |e| e + 1)];
        rest = &rest[word.len()..];
        head = match word {
            "#if" | "#key" | "@html" | "@render" | "@attach" | "@debug" => Head::Code,
            ":else" => {
                rest = rest.trim_start();
                rest = rest.strip_prefix("if").unwrap_or(rest);
                Head::Code
            }
            "#each" => Head::Each,
            "@const" => Head::Constant,
            _ => Head::Unknown,
        };
    }
    if !rest.trim().is_empty() {
        out.regions.push(Region {
            span: Span::new(close - rest.len(), close),
            head,
            template: true,
            attr: None,
        });
    }
    Some(close + 1)
}
