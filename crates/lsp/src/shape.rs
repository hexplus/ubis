//! Where in a document the cursor is. Works on the text as it stands, which
//! while typing is rarely complete.

use ubis_syntax::{AtRule, Item, Span, parse};

/// The at-rules around an offset, outermost first.
pub fn around(items: &[Item], at: usize) -> Vec<&AtRule> {
    let mut out = Vec::new();
    let mut items = items;
    loop {
        let inside = |s: Span| s.start <= at && at <= s.end;
        let next = items.iter().find_map(|i| match i {
            Item::At(r) if inside(r.span) => Some((Some(r), &r.items)),
            Item::Style(r) if inside(r.span) => Some((None, &r.items)),
            _ => None,
        });
        let Some((rule, inner)) = next else {
            return out;
        };
        out.extend(rule);
        items = inner;
    }
}

fn wordy(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_'
}

/// The name at or right before the offset; empty if there is none.
pub fn word(text: &str, at: usize) -> Span {
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| wordy(*c))
        .last()
        .map_or(at, |(i, _)| i);
    let len = text[at..].find(|c| !wordy(c)).unwrap_or(text.len() - at);
    Span::new(start, at + len)
}

/// The text from the start of the declaration or rule up to the offset.
pub fn statement(text: &str, at: usize) -> &str {
    let start = text[..at].rfind(['{', '}', ';']).map_or(0, |p| p + 1);
    let mut s = &text[start..at];
    if let Some(p) = s.rfind("*/") {
        s = &s[p + 2..];
    }
    s.trim_start()
}

/// In `name(a, b` the name, when the offset is inside the parentheses.
pub fn call(statement: &str) -> Option<&str> {
    let open = statement.rfind('(')?;
    if statement[open..].contains(')') {
        return None;
    }
    let before = &statement[..open];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| wordy(*c))
        .last()?
        .0;
    Some(&before[start..])
}

/// The class string around an offset in markup or a script.
///
/// Recognized by `class` shortly before the quote, as in `class="`,
/// `className={"`, `:class="['`, `classList.add("` and `classes("`.
pub fn class_string(text: &str, at: usize) -> Option<Span> {
    const FAR: usize = 2000;
    let quote = |c: char| matches!(c, '"' | '\'' | '`');
    let from = floor(text, at.saturating_sub(FAR));
    let open = from + text[from..at].rfind(quote)?;
    let mark = text[open..].chars().next()?;
    let to = floor(text, (at + FAR).min(text.len()));
    let close = at + text[at..to].find([mark, '\n', '<'])?;
    let inner = Span::new(open + 1, close);
    if text[open + 1..close].contains(['<', '>', '=', ';', '(']) {
        return None;
    }
    // In the same tag or statement, and not in an attribute after it.
    let before = &text[floor(text, open.saturating_sub(120))..open];
    let class = before.to_ascii_lowercase().rfind("class")?;
    let between = &before[class + 5..];
    // Attributes in between end the search: `class="a" id="b"`.
    let closed = between.contains(['>', ';']) || between.matches('=').count() > 1;
    let other = between.contains('=') && {
        let value = between.split('=').nth(1).unwrap_or("").trim_start();
        value.starts_with(quote) && value[1..].contains(value.chars().next().unwrap_or('"'))
    };
    // The second argument of `classes()` is not a class string.
    let choices = between.starts_with("es(") && between.contains(',');
    (!closed && !other && !choices).then_some(inner)
}

fn floor(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The classes in a string, each with its place. Pieces of templates, such
/// as `${x}`, are not among them.
pub fn classes(text: &str, span: Span) -> Vec<(&str, Span)> {
    let s = span.of(text);
    s.split(|c: char| c.is_whitespace() || "{}$".contains(c))
        .filter(|w| !w.is_empty())
        .map(|w| {
            let start = span.start + (w.as_ptr() as usize - s.as_ptr() as usize);
            (w, Span::new(start, start + w.len()))
        })
        .collect()
}

/// The document as ordinary CSS in which every position is the same. An
/// editor can ask its own CSS support about properties, values and colors.
pub fn as_css(text: &str) -> String {
    let mut out: Vec<char> = Vec::new();
    let mut done = 0;
    let mut heads = Vec::new();
    directives(&parse(text).items, &mut heads);
    for (span, block) in heads {
        out.extend(text[done..span.start].chars());
        for (i, c) in span.of(text).chars().enumerate() {
            let fill = match c {
                '\n' | '\r' => c,
                _ if !block => ' ',
                _ if i == 0 => '.',
                _ => '_',
            };
            // As many UTF-16 units as before.
            out.extend(std::iter::repeat_n(fill, c.len_utf16()));
        }
        done = span.end;
    }
    out.extend(text[done..].chars());
    out.into_iter().collect()
}

/// What precedes the block of each directive, or all of one without.
fn directives(items: &[Item], out: &mut Vec<(Span, bool)>) {
    for item in items {
        match item {
            Item::At(r) => {
                let ours = ubis_compiler::DIRECTIVES.contains(&r.name.as_str());
                match r.body {
                    Some(body) if ours => {
                        out.push((Span::new(r.span.start, body.start - 1), true));
                    }
                    None if ours => out.push((r.span, false)),
                    _ => {}
                }
                directives(&r.items, out);
            }
            Item::Style(r) => directives(&r.items, out),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text with `|` for the cursor.
    fn cursor(text: &str) -> (String, usize) {
        (text.replacen('|', "", 1), text.find('|').unwrap())
    }

    #[test]
    fn words_statements_and_calls() {
        let (t, at) = cursor("a: var(--co|lor)");
        assert_eq!(word(&t, at).of(&t), "--color");
        let (t, at) = cursor("x {} /* { */ @variant tone(a, |");
        assert_eq!(statement(&t, at), "@variant tone(a, ");
        assert_eq!(call(statement(&t, at)), Some("tone"));
        assert_eq!(call("@variant tone(a) si"), None);
        assert_eq!(call("("), None);
    }

    #[test]
    fn class_strings() {
        for (text, want) in [
            ("<b class=\"a |b\">", Some("a b")),
            ("<b class=\"|\">", Some("")),
            ("<b className={'a |'}>", Some("a ")),
            ("<b className={`a ${x}| b`}>", Some("a ${x} b")),
            ("<b :class=\"['a|', x]\">", Some("a")),
            ("e.classList.add('a|')", Some("a")),
            ("classes(\"a|\", { tone })", Some("a")),
            ("<b class=\"a\" id=\"b|\">", None),
            ("<b class=\"a\">b|</b><b class=\"c\">", None),
            ("<b class=\"a\"> \"b|\"", None),
            ("classes('a', { tone: 'b|' })", None),
            ("const x = 'a|'", None),
            ("a|b", None),
        ] {
            let (t, at) = cursor(text);
            assert_eq!(class_string(&t, at).map(|s| s.of(&t)), want, "{text}");
        }
        let t = "a  ${b} c";
        let found: Vec<_> = classes(t, Span::new(0, t.len()))
            .iter()
            .map(|c| c.0)
            .collect();
        assert_eq!(found, ["a", "b", "c"]);
    }

    #[test]
    fn plain_css_keeps_every_position() {
        let text = "@tokens { --a: red; }\n@recipe b {\n  @axis t(x, y);\n  color: red;\n  \
                    @variant t(x) { @slot é { top: 0 } }\n  &:hover { top: 0 }\n}\n.c { top: 0 }";
        let css = as_css(text);
        assert_eq!(
            css,
            "._______{ --a: red; }\n._________{\n                \n  color: red;\n  \
             ._____________{ ._______{ top: 0 } }\n  &:hover { top: 0 }\n}\n.c { top: 0 }"
        );
        let units =
            |s: &str| -> Vec<usize> { s.lines().map(|l| l.encode_utf16().count()).collect() };
        assert_eq!(units(text), units(&css));
        // While typing.
        for (i, _) in text.char_indices() {
            assert_eq!(units(&text[..i]), units(&as_css(&text[..i])));
        }
    }
}
