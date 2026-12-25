//! Finds the elements in markup and scripts, and the classes written on them.

use ubis_analysis::Source;
use ubis_syntax::Span;

/// Files that are read as markup.
pub const SUFFIXES: [&str; 13] = [
    ".html", ".htm", ".jsx", ".tsx", ".js", ".mjs", ".cjs", ".ts", ".mts", ".cts", ".vue",
    ".svelte", ".astro",
];

pub fn script(file: &Source) -> bool {
    [".js", ".mjs", ".cjs", ".ts", ".mts", ".cts", ".jsx", ".tsx"]
        .iter()
        .any(|e| file.path.ends_with(e))
}

#[derive(Debug, Default, PartialEq)]
pub struct Element {
    pub classes: Vec<(String, Span)>,
    /// `data-*` attributes that are written out: name, value, and both.
    pub attrs: Vec<(String, String, Span)>,
    /// Some binding may add classes that are not listed.
    pub dynamic: bool,
    /// Certainly an element rather than a component, which may do anything
    /// with the class.
    pub native: bool,
    /// Expressions that give more classes, as in `className={on ? "a b" : "a"}`,
    /// and whether lists and objects in them are joined, as in Vue.
    pub bound: Vec<(Span, bool)>,
    /// Text that has expressions in braces in it, as in Svelte.
    pub mixed: Vec<Span>,
    /// `class:name={on}`
    pub toggled: Vec<(String, Span)>,
    /// Objects whose properties become attributes, as in `{...props}`.
    pub spreads: Vec<Span>,
    /// Some binding may add classes in another way.
    pub unread: bool,
    /// Where the tag's name is; empty for `{ class: "…" }`.
    pub name: Span,
}

/// Tags with literal attributes, in HTML, JSX and single-file components,
/// and `{ class: "..." }` in scripts. This is not a parser for any of these
/// languages; what it cannot read it leaves out.
pub fn scan(src: &str, script: bool) -> Vec<Element> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let find = |from: usize, what: &str| src[from..].find(what).map(|p| from + p + what.len());
    while i < b.len() {
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            i = find(i, "-->").unwrap_or(b.len());
        } else if script && rest.starts_with(b"/*") {
            i = find(i + 2, "*/").unwrap_or(b.len());
        } else if script
            && rest.starts_with(b"//")
            && !matches!(
                i.checked_sub(1).map(|p| b[p]),
                Some(b':' | b'"' | b'\'' | b'`')
            )
        {
            i = find(i, "\n").unwrap_or(b.len());
        } else if b[i] == b'<' && rest.get(1).is_some_and(u8::is_ascii_alphabetic) {
            let (element, next) = tag(src, i + 1);
            let name = src[i + 1..]
                .split(|c: char| !c.is_ascii_alphanumeric())
                .next();
            i = next;
            if let Some(e) = element {
                let any = !e.classes.is_empty()
                    || !e.bound.is_empty()
                    || !e.toggled.is_empty()
                    || !e.spreads.is_empty()
                    || e.unread;
                if any {
                    out.push(e);
                }
                if !script
                    && let Some(n) = name.filter(|n| raw_text(n))
                    && b[i - 1] == b'>'
                    && b[i - 2] != b'/'
                {
                    i = end_tag(src, i, n);
                }
            }
        } else if script && (rest.starts_with(b"class") || rest.starts_with(b"className")) {
            let (element, next) = property(src, i);
            out.extend(element);
            i = next;
        } else {
            i += 1;
        }
    }
    out
}

/// Is what is in this element text for browsers, whatever it looks like? The
/// name is as it was written: `<Title>` is a component.
pub fn raw_text(name: &str) -> bool {
    const RAW: [&str; 8] = [
        "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes",
    ];
    let one_case = !name.bytes().any(|c| c.is_ascii_uppercase())
        || !name.bytes().any(|c| c.is_ascii_lowercase());
    one_case && RAW.iter().any(|r| name.eq_ignore_ascii_case(r))
}

/// Where `</name` comes, in any case.
pub fn end_tag(src: &str, from: usize, name: &str) -> usize {
    let mut i = from;
    while let Some(p) = src[i..].find("</") {
        i += p;
        let after = src.as_bytes().get(i + 2..i + 2 + name.len());
        if after.is_some_and(|a| a.eq_ignore_ascii_case(name.as_bytes())) {
            return i;
        }
        i += 2;
    }
    src.len()
}

pub fn skip_space(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// `class: "a b"` inside an object literal.
fn property(src: &str, start: usize) -> (Option<Element>, usize) {
    let b = src.as_bytes();
    let mut i = start + 5;
    if src[start..].starts_with("className") {
        i = start + 9;
    }
    let before = b[..start].iter().rev().find(|c| !c.is_ascii_whitespace());
    let colon = skip_space(b, i);
    if !matches!(before, Some(b'{' | b',')) || b.get(colon) != Some(&b':') {
        return (None, i);
    }
    match literal(src, skip_space(b, colon + 1)) {
        Some(span) => {
            let classes = words(src, span);
            (
                Some(Element {
                    classes,
                    ..Element::default()
                }),
                span.end + 1,
            )
        }
        None => (None, i),
    }
}

/// A string without interpolation at `i`; the span excludes the quotes.
pub fn literal(src: &str, i: usize) -> Option<Span> {
    let quote = *src.as_bytes().get(i)?;
    if !matches!(quote, b'"' | b'\'' | b'`') {
        return None;
    }
    let len = src[i + 1..].find(quote as char)?;
    let span = Span::new(i + 1, i + 1 + len);
    let text = span.of(src);
    (!text.contains('\\') && !(quote == b'`' && text.contains("${"))).then_some(span)
}

/// Attributes that hold an expression for the class.
const BINDINGS: [&str; 3] = [":class", "v-bind:class", "x-bind:class"];

/// Class names in a string, leaving out any that contain a placeholder.
fn words(src: &str, span: Span) -> Vec<(String, Span)> {
    let text = span.of(src);
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = None;
    let mut broken = false;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match c {
            '{' => (depth, broken) = (depth + 1, true),
            '}' => (depth, broken) = (depth - 1, true),
            _ => {}
        }
        if c.is_ascii_whitespace() && depth <= 0 {
            if let Some(s) = start.take()
                && !broken
            {
                let at = Span::new(span.start + s, span.start + i);
                out.push((at.of(src).to_string(), at));
            }
            broken = false;
        } else {
            start = start.or(Some(i));
        }
    }
    out
}

/// A tag as it is written.
#[derive(Debug)]
pub struct Tag {
    pub name: Span,
    pub attrs: Vec<Attr>,
    /// After the `>`.
    pub end: usize,
    pub closed: bool,
}

#[derive(Debug)]
pub struct Attr {
    /// Empty for `{...props}` and the like.
    pub name: Span,
    pub value: Given,
}

/// What an attribute is given, without quotes or braces.
#[derive(Clone, Copy, Debug)]
pub enum Given {
    Nothing,
    Text(Span),
    Code(Span),
    /// Between backticks, as Astro allows.
    Template(Span),
}

/// The tag whose name starts here. `None` when it turns out not to be one.
pub fn attributes(src: &str, start: usize) -> Option<Tag> {
    let b = src.as_bytes();
    let name = |c: &u8| !c.is_ascii_whitespace() && !b"=>/\"'{}<".contains(c);
    let word = |mut i: usize| {
        while b.get(i).is_some_and(name) {
            i += 1;
        }
        i
    };
    let mut i = word(start);
    let mut out = Tag {
        name: Span::new(start, i),
        attrs: Vec::new(),
        end: 0,
        closed: false,
    };
    loop {
        i = skip_space(b, i);
        match b.get(i)? {
            b'>' => {
                out.closed = b[i - 1] == b'/';
                out.end = i + 1;
                return Some(out);
            }
            b'/' => i += 1,
            b'{' => {
                let end = braces(b, i)?;
                out.attrs.push(Attr {
                    name: Span::new(i, i),
                    value: Given::Code(Span::new(i + 1, end - 1)),
                });
                i = end;
            }
            c if name(c) => {
                let attr = Span::new(i, word(i));
                i = attr.end;
                let eq = skip_space(b, i);
                let mut value = Given::Nothing;
                if b.get(eq) == Some(&b'=') {
                    i = skip_space(b, eq + 1);
                    let from = i;
                    (value, i) = match b.get(i) {
                        Some(q @ (b'"' | b'\'')) => {
                            let end = i + 1 + src[i + 1..].find(*q as char)?;
                            (Given::Text(Span::new(i + 1, end)), end + 1)
                        }
                        Some(b'{') => {
                            let end = braces(b, i)?;
                            (Given::Code(Span::new(i + 1, end - 1)), end)
                        }
                        Some(b'`') => {
                            let end = i + 1 + src[i + 1..].find('`')?;
                            (Given::Template(Span::new(i + 1, end)), end + 1)
                        }
                        _ => {
                            // Without quotes, as in `type=text/css`.
                            let mut end = word(from);
                            while b.get(end) == Some(&b'/') && b.get(end + 1).is_some_and(name) {
                                end = word(end + 1);
                            }
                            (Given::Text(Span::new(from, end)), end)
                        }
                    };
                }
                out.attrs.push(Attr { name: attr, value });
            }
            _ => return None,
        }
    }
}

/// Read what a tag says about classes. `None` when it is not a tag.
pub fn tag(src: &str, start: usize) -> (Option<Element>, usize) {
    let b = src.as_bytes();
    let Some(tag) = attributes(src, start) else {
        return (None, start);
    };
    let mut e = Element {
        native: tag
            .name
            .of(src)
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
        name: tag.name,
        ..Element::default()
    };
    for a in &tag.attrs {
        let attr = a.name.of(src);
        if let (true, Given::Code(code)) = (attr.is_empty(), a.value) {
            // `{...props}`, or `{name}` for `name={name}`.
            e.dynamic = true;
            let text = code.of(src).trim();
            if text.starts_with("...") {
                let from = code.start + code.of(src).find("...").unwrap_or(0) + 3;
                e.spreads.push(Span::new(from, code.end));
            } else if text == "class" || text == "className" {
                e.bound.push((code, true));
            } else if !text.chars().all(|c| c.is_alphanumeric() || c == '_') {
                e.unread = true;
            }
            continue;
        }
        let is_class = attr == "class" || attr == "className";
        let quoted = BINDINGS.contains(&attr);
        let lists = ["classList", "class:list"].contains(&attr);
        if let (false, Some(class)) = (lists, attr.strip_prefix("class:")) {
            e.dynamic = true;
            let at = Span::new(a.name.end - class.len(), a.name.end);
            e.toggled.push((class.to_string(), at));
            continue;
        }
        let all = matches!(attr, "v-bind" | "x-bind");
        if all || (!is_class && attr.to_ascii_lowercase().contains("class")) {
            e.dynamic = true; // :class, [ngClass], classList
        }
        if let ("v-bind", Given::Text(object)) = (attr, a.value) {
            e.spreads.push(object);
            continue;
        }
        let bound = match a.value {
            Given::Code(code) if is_class || lists => {
                let inner = skip_space(b, code.start);
                let whole = literal(src, inner)
                    .filter(|s| is_class && skip_space(b, s.end + 1) == code.end);
                if let Some(text) = whole {
                    e.classes.extend(words(src, text));
                    continue;
                }
                Some((code, lists || attr == "class"))
            }
            Given::Template(text) if is_class || lists => {
                // With the backticks.
                Some((Span::new(text.start - 1, text.end + 1), false))
            }
            Given::Text(text) if quoted => Some((text, true)),
            _ => None,
        };
        if let Some((code, lists)) = bound {
            e.dynamic = true;
            match code.of(src).trim().is_empty() {
                true => e.unread = true,
                false => e.bound.push((code, lists)),
            }
            continue;
        }
        match a.value {
            Given::Text(text) if is_class => {
                if text.of(src).contains('{') {
                    e.dynamic = true;
                    e.mixed.push(text);
                }
                e.classes.extend(words(src, text));
            }
            Given::Text(v) if attr.starts_with("data-") => {
                let whole = Span::new(a.name.start, v.end);
                e.attrs
                    .push((attr.to_string(), v.of(src).to_string(), whole));
            }
            Given::Code(code) if attr.starts_with("data-") => {
                let inner = skip_space(b, code.start);
                let text = literal(src, inner).filter(|s| skip_space(b, s.end + 1) == code.end);
                if let Some(v) = text {
                    let whole = Span::new(a.name.start, v.end);
                    e.attrs
                        .push((attr.to_string(), v.of(src).to_string(), whole));
                }
            }
            _ => e.unread |= all || (!is_class && attr.to_ascii_lowercase().contains("class")),
        }
    }
    (Some(e), tag.end)
}

/// Index after the brace that closes the one at `i`, minding strings.
pub fn braces(b: &[u8], mut i: usize) -> Option<usize> {
    // Longer attribute values than this are not worth quadratic scanning.
    let b = &b[..b.len().min(i + (1 << 14))];
    let mut depth = 0;
    while i < b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(src: &str, script: bool) -> Vec<String> {
        scan(src, script)
            .iter()
            .map(|e| {
                let c: Vec<_> = e.classes.iter().map(|c| c.0.as_str()).collect();
                format!("{}{}", c.join(" "), if e.dynamic { " +" } else { "" })
            })
            .collect()
    }

    #[test]
    fn html_and_components() {
        for (src, want) in [
            ("<p class=\"a  b\n c\">x</p>", vec!["a b c"]),
            ("<p class=a>", vec!["a"]),
            ("<p id='>' class='a'/>", vec!["a"]),
            ("<!-- <p class='x'> --><p class='a'>", vec!["a"]),
            ("<script>'<p class=x>'</script><p class='a'>", vec!["a"]),
            ("<p class=\"a\" :class=\"{ b: c }\">", vec!["a +"]),
            ("<p class=\"a\" [class.b]=\"c > d\">", vec!["a +"]),
            ("<p class=\"a {b ? 'c d' : ''} e\">", vec!["a e +"]),
            ("<p class=\"a {{ b }}-x e\">", vec!["a e +"]),
            ("<p class:b={c} class='a'>", vec!["a +"]),
            ("1 < 2 and <3", vec![]),
            ("<p class=\"a", vec![]),
        ] {
            assert_eq!(found(src, false), want, "{src}");
        }
    }

    #[test]
    fn scripts() {
        for (src, want) in [
            (
                "f(<b className=\"a b\" onClick={() => { x(\"}\") }}>it's</b>)",
                vec!["a b"],
            ),
            ("<b className={\"a b\"} />", vec!["a b"]),
            ("<b className={`a ${b}`} />", vec![" +"]),
            ("<b {...p} className='a' />", vec!["a +"]),
            (
                "// <b class='x'>\n/* <b class='x'> */ <b class='a'>",
                vec!["a"],
            ),
            ("'http://x'; <b class='a'>", vec!["a"]),
            ("div({ class: \"a b\", id: 'x' })", vec!["a b"]),
            ("class A { b() {} } x.class = 'y'", vec![]),
            ("const x: Array<T> = a<b && c>d;", vec![]),
        ] {
            assert_eq!(found(src, true), want, "{src}");
        }
    }

    #[test]
    fn hostile_input_terminates() {
        for src in [
            "<a ".repeat(20_000),
            "<a b={".repeat(5_000),
            "<a b=\"".repeat(20_001),
        ] {
            scan(&src, true);
            scan(&src, false);
        }
    }
}
