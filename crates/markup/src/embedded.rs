//! CSS inside of HTML and components.

use crate::scan::{Given, attributes};
use ubis_syntax::Span;

#[derive(Debug, Default, PartialEq)]
pub struct Embedded {
    /// The contents of `<style>` elements.
    pub sheets: Vec<Span>,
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
    let mut i = 0;
    let find = |from: usize, what: &str| src[from..].find(what).map(|p| from + p);
    while let Some(at) = src.get(i..).and_then(|r| r.find('<')).map(|p| i + p) {
        i = at + 1;
        if b[at..].starts_with(b"<!--") {
            i = find(at, "-->").unwrap_or(b.len());
            continue;
        }
        if !b.get(i).is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        let Some(tag) = attributes(src, i) else {
            continue;
        };
        i = tag.end;
        let name = tag.name.of(src).to_ascii_lowercase();
        let mut css = true;
        for a in &tag.attrs {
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
        if tag.closed || !matches!(name.as_str(), "style" | "script") {
            continue;
        }
        let end = end_tag(src, i, &name);
        if name == "style" {
            let body = Span::new(i, end);
            if css && !filled(body.of(src)) {
                out.sheets.push(body);
            } else {
                out.other += 1;
            }
        }
        i = end;
    }
    out
}

/// Where `</name` comes, in any case.
fn end_tag(src: &str, from: usize, name: &str) -> usize {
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
        ] {
            assert_eq!(show(src), want, "{src}");
        }
    }
}
