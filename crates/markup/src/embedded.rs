//! CSS inside of HTML and components.

use crate::scan::{Given, Tag, attributes, end_tag, raw_text};
use ubis_syntax::Span;

#[derive(Debug, Default, PartialEq)]
pub struct Embedded {
    /// The contents of `<style>` elements.
    pub sheets: Vec<Span>,
    /// What each says about where it applies: `true` for `scoped` and `module`,
    /// `false` for `global` and `is:global`.
    pub own: Vec<Option<bool>>,
    /// The values of `style` attributes, in quotes.
    pub inline: Vec<Span>,
    /// Styles that are not CSS, such as `<style lang="scss">`, or that
    /// another language fills in.
    pub other: usize,
}

/// For HTML and components, but not for scripts.
pub fn embedded(src: &str) -> Embedded {
    let b = src.as_bytes();
    let mut out = Embedded::default();
    let mut i = front(src);
    // Where the text began that is before the next tag.
    let mut text = i;
    let mut braces = Braces::default();
    let find = |from: usize, what: &str| src[from..].find(what).map(|p| from + p);
    while let Some(at) = src.get(i..).and_then(|r| r.find('<')).map(|p| i + p) {
        i = at + 1;
        if b[at..].starts_with(b"<!--") {
            i = find(at, "-->").unwrap_or(b.len());
            text = i;
            continue;
        }
        if !b.get(i).is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        let Some(tag) = attributes(src, i) else {
            continue;
        };
        i = tag.end;
        // What such a string is for is not known.
        if braces.quoted(&src[text..at]) {
            i = at + 1;
            text = at;
            continue;
        }
        braces = Braces::default();
        text = i;
        let name = tag.name.of(src).to_ascii_lowercase();
        let (mut css, mut own) = (true, None);
        for a in &tag.attrs {
            match a.name.of(src) {
                "scoped" | "module" => own = Some(true),
                "global" | "is:global" => own = Some(false),
                _ => {}
            }
            let Given::Text(value) = a.value else {
                continue;
            };
            let text = value.of(src);
            match a.name.of(src) {
                "style" if matches!(b[value.start - 1], b'"' | b'\'') && !text.is_empty() => {
                    if filled(text) || text.contains(['{', '&']) {
                        out.other += 1;
                    } else {
                        out.inline.push(value);
                    }
                }
                "lang" => css &= matches!(text, "css" | "postcss"),
                "type" => css &= text.is_empty() || text.eq_ignore_ascii_case("text/css"),
                _ => {}
            }
        }
        if tag.closed || !raw_text(tag.name.of(src)) {
            continue;
        }
        let end = end_tag(src, i, &name);
        if name == "style" {
            let body = Span::new(i, end);
            if css && !filled(body.of(src)) {
                out.sheets.push(body);
                out.own.push(own);
            } else {
                out.other += 1;
            }
        }
        i = end;
        text = end;
    }
    out
}

/// All tags of markup or a script, without what is in `<script>`, `<style>` and
/// others that contain text.
pub fn tags(src: &str, script: bool) -> Vec<Tag> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = src.get(i..).and_then(|r| r.find('<')).map(|p| i + p) {
        i = at + 1;
        if b[at..].starts_with(b"<!--") {
            i = src[at..].find("-->").map_or(b.len(), |p| at + p);
            continue;
        }
        if !b.get(i).is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        let Some(tag) = attributes(src, i) else {
            continue;
        };
        i = tag.end;
        let name = tag.name.of(src);
        if !script && !tag.closed && raw_text(name) {
            i = end_tag(src, i, name);
        }
        out.push(tag);
    }
    out
}

/// Where the first lines between `---` end, which are a script in Astro and
/// data elsewhere.
fn front(src: &str) -> usize {
    let text = src.trim_start_matches('\u{feff}').trim_start();
    let from = src.len() - text.len();
    let Some(rest) = text
        .strip_prefix("---")
        .filter(|r| r.starts_with(['\n', '\r']))
    else {
        return 0;
    };
    let end = rest.find("\n---").map(|p| from + 3 + p + 4);
    end.unwrap_or(0)
}

/// Expressions in braces in the text after a tag, as in `{{ '<style>' }}`.
#[derive(Default)]
struct Braces {
    depth: usize,
    quote: Option<char>,
    escaped: bool,
}

impl Braces {
    /// Reads on; says whether this ends in a string.
    fn quoted(&mut self, text: &str) -> bool {
        for c in text.chars() {
            match (self.quote, c) {
                _ if self.escaped => self.escaped = false,
                (Some(_), '\\') => self.escaped = true,
                (Some(q), c) if q == c => self.quote = None,
                (Some(_), _) => {}
                (None, '{') => self.depth += 1,
                (None, '}') => self.depth = self.depth.saturating_sub(1),
                (None, '"' | '\'' | '`') if self.depth > 0 => self.quote = Some(c),
                _ => {}
            }
        }
        self.quote.is_some()
    }
}

/// Has it parts that a template language fills in?
fn filled(css: &str) -> bool {
    ["{{", "{%", "<%", "<?", "${", "@{", "#{"]
        .iter()
        .any(|m| css.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_in_markup() {
        let show = |src: &str| {
            let e = embedded(src);
            let text = |l: &[Span]| l.iter().map(|s| s.of(src)).collect::<Vec<_>>().join("|");
            format!("{} / {} / {}", text(&e.sheets), text(&e.inline), e.other)
        };
        for (src, want) in [
            ("<style>.a{}</style><p style='top:0'>", ".a{} / top:0 / 0"),
            ("<STYLE type=text/css>a</Style >b", "a /  / 0"),
            ("<style lang=\"scss\">$a:1</style>", " /  / 1"),
            ("<style scoped>é</style>", "é /  / 0"),
            ("<style>a{top:{{x}}}</style>", " /  / 1"),
            ("<p style=\"top:{{x}}\" style=top:0>", " /  / 1"),
            (
                "<!--<style>a</style>--><script>'<style>b'</script>",
                " /  / 0",
            ),
            ("<style>never closed", "never closed /  / 0"),
            ("a < b <", " /  / 0"),
            // Text, whatever it looks like.
            (
                "<textarea><style>a</style></textarea><style>b</style>",
                "b /  / 0",
            ),
            (
                "<TITLE><style>a</style></TITLE><xmp><p style='top:0'></xmp>",
                " /  / 0",
            ),
            ("<Title><style>a</style></Title>", "a /  / 0"),
            (
                "---\nconst s = '<style>a</style>';\n---\n<style>b</style>",
                "b /  / 0",
            ),
            (
                "<p>{{ '<style>a</style>' }}</p><style>b</style>",
                "b /  / 0",
            ),
            ("<p>{on ? \"x <style>a</style>\" : ''}</p>", " /  / 0"),
            (
                "<p>{on && <style>a</style>} it's</p><style>b</style>",
                "a|b /  / 0",
            ),
        ] {
            assert_eq!(show(src), want, "{src}");
        }
    }
}
