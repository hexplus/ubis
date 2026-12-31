//! What attributes and text decide: states of forms and links, the language,
//! and the direction. Where browsers differ, or a person or a script can change
//! the answer, it is unknown.
//!
//! `tests/browser/states.test.mjs` compares with browsers.

use crate::explain::Element;
use crate::matching::disabled;
use crate::page::Page;
use ubis_cascade::Tri;

/// Values of `type` that mean something. Any other is `text`.
const TYPES: &str = " hidden text search tel url email password date month week time \
    datetime-local number range color checkbox radio file submit image reset button ";
/// Nothing is entered into these.
const PRESSED: &str = " hidden range submit image reset button ";
/// Fields that show the placeholder; browsers differ on [`DATES`] and `color`.
const TYPED: &str = " text search tel url email password number ";
const DATES: &str = " date month week time datetime-local ";

fn among(list: &str, name: &str) -> bool {
    list.contains(&format!(" {name} "))
}

fn yes(b: bool) -> Tri {
    if b { Tri::Yes } else { Tri::No }
}

fn not(t: Tri) -> Tri {
    match t {
        Tri::Yes => Tri::No,
        Tri::No => Tri::Yes,
        Tri::Unknown => Tri::Unknown,
    }
}

/// An attribute: `None` if that is open, `Some(None)` if it is missing. A value
/// that could not be read is `Some(Some(None))`.
fn attribute<'a>(e: &'a Element, name: &str) -> Option<Option<Option<&'a str>>> {
    let same = |a: &String| a.eq_ignore_ascii_case(name);
    match e.attrs.iter().find(|a| same(&a.0)) {
        Some(_) if e.unclear.iter().any(same) => Some(Some(None)),
        Some(a) => Some(Some(Some(&a.1))),
        None if e.exact || e.absent.iter().any(same) => Some(None),
        None => None,
    }
}

fn has(e: &Element, name: &str) -> Tri {
    attribute(e, name).map_or(Tri::Unknown, |a| yes(a.is_some()))
}

/// The `type` of an `<input>`, if that is known.
fn kind(e: &Element) -> Option<String> {
    let value = match attribute(e, "type")? {
        None => "text",
        Some(value) => value?,
    };
    let value = value.to_ascii_lowercase();
    let known = !value.contains(' ') && among(TYPES, &value);
    Some(if known { value } else { "text".into() })
}

/// Is it an element of SVG or MathML, as far as the page says?
pub(crate) fn foreign(page: &Page, node: usize) -> bool {
    let line = std::iter::once(node).chain(page.above(node));
    for x in line {
        match page.nodes[x].tag() {
            Some("svg" | "math") => return true,
            Some("foreignObject") if x != node => return false,
            _ => {}
        }
    }
    false
}

/// Is an element with this name in this state? For names in lower case, without
/// a `-` in them.
pub(crate) fn decided(state: &str, tag: &str, node: usize, page: &Page) -> Tri {
    let e = &page.nodes[node].element;
    let input = tag == "input";
    let link = || match has(e, "href") {
        // Links in SVG can have another name for it.
        Tri::No if attribute(e, "xlink:href") != Some(None) => Tri::Unknown,
        t => t,
    };
    if matches!(state, "any-link" | "link" | "visited") {
        return match tag {
            "a" | "area" if state == "any-link" => link(),
            "a" | "area" => link().and(Tri::Unknown),
            _ => Tri::No,
        };
    }
    if state == "defined" {
        // Others can be waiting for a script, which not all browsers allow.
        return not(has(e, "is")).or(Tri::Unknown);
    }
    if foreign(page, node) {
        return Tri::Unknown;
    }
    let kind = if input { kind(e) } else { None };
    let kind = kind.as_deref();
    let of = |list: &str| kind.map_or(Tri::Unknown, |k| yes(among(list, k)));
    let readonly = || {
        let own = if input || tag == "textarea" {
            has(e, "readonly")
        } else {
            Tri::No
        };
        own.or(disabled(tag, node, page))
    };
    match state {
        "required" => match tag {
            "input" => match kind {
                Some(k) if k != "color" => not(of(PRESSED)).and(has(e, "required")),
                _ => has(e, "required").and(Tri::Unknown),
            },
            "select" | "textarea" => has(e, "required"),
            _ => Tri::No,
        },
        "optional" => match tag {
            "input" if kind.is_none_or(|k| k == "color" || among(PRESSED, k)) => Tri::Unknown,
            "input" | "select" | "textarea" => not(has(e, "required")),
            "button" => Tri::Unknown,
            _ => Tri::No,
        },
        "read-write" => writable(page, node, tag, kind, &readonly),
        "read-only" => not(writable(page, node, tag, kind, &readonly)),
        "placeholder-shown" => match tag {
            // And nothing has been entered, or is there from the beginning.
            "input" => {
                let shows = of(TYPED).or(of(DATES).or(of(" color ")).and(Tri::Unknown));
                shows.and(has(e, "placeholder")).and(Tri::Unknown)
            }
            "textarea" => has(e, "placeholder").and(Tri::Unknown),
            _ => Tri::No,
        },
        "checked" if input => of(" checkbox radio ").and(Tri::Unknown),
        "indeterminate" => match tag {
            "input" => of(" checkbox radio ").and(Tri::Unknown),
            "progress" => match attribute(e, "value") {
                Some(None) => Tri::Yes,
                Some(Some(Some(v))) if number(v) => Tri::No,
                _ => Tri::Unknown,
            },
            _ => Tri::No,
        },
        "default" => match (tag, kind) {
            ("input", Some("checkbox" | "radio")) => has(e, "checked"),
            // The first button of a form.
            ("input", None | Some("submit" | "image")) | ("button", _) => Tri::Unknown,
            ("option", _) => has(e, "selected"),
            _ => Tri::No,
        },
        "valid" | "invalid" | "user-valid" | "user-invalid" => match tag {
            "form" | "fieldset" => Tri::Unknown,
            "input" if matches!(kind, Some("hidden" | "button" | "reset")) => Tri::No,
            // Nobody can correct these, so they are not checked.
            "input" | "textarea" | "select" | "button" => not(readonly()).and(Tri::Unknown),
            _ => Tri::No,
        },
        "in-range" | "out-of-range" => match tag {
            "input" => {
                let limited = of(DATES).or(of(" number range "));
                limited.and(not(readonly())).and(Tri::Unknown)
            }
            _ => Tri::No,
        },
        "open" => match tag {
            "details" | "dialog" => has(e, "open"),
            "select" | "input" => Tri::Unknown,
            _ => Tri::No,
        },
        "popover-open" => has(e, "popover").and(Tri::Unknown),
        "target" if tag != "a" => has(e, "id").and(Tri::Unknown),
        _ => Tri::Unknown,
    }
}

/// Every browser reads this as a number.
fn number(v: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    v.split_once('.')
        .map_or(digits(v), |(a, b)| digits(a) && digits(b))
}

fn writable(
    page: &Page,
    node: usize,
    tag: &str,
    kind: Option<&str>,
    readonly: &dyn Fn() -> Tri,
) -> Tri {
    let editable = editable(page, node);
    let field = match (tag, kind) {
        ("textarea", _) => true,
        ("input", Some(k)) => among(TYPED, k) || among(DATES, k),
        ("input", None) => return Tri::Unknown,
        _ => false,
    };
    match tag {
        "input" | "textarea" if editable != Tri::No => Tri::Unknown,
        "input" if kind == Some("color") => not(readonly()).and(Tri::Unknown),
        _ if field => not(readonly()),
        "input" => Tri::No,
        _ => editable,
    }
}

/// Is the element in something with `contenteditable`?
fn editable(page: &Page, node: usize) -> Tri {
    let mut odd = false;
    for x in std::iter::once(node).chain(page.above(node)) {
        let Some(value) = attribute(&page.nodes[x].element, "contenteditable") else {
            return Tri::Unknown;
        };
        let value = match value {
            None => continue,
            Some(None) => return Tri::Unknown,
            Some(Some(v)) => v.to_ascii_lowercase(),
        };
        match value.as_str() {
            "" | "true" | "plaintext-only" => {
                return if odd { Tri::Unknown } else { Tri::Yes };
            }
            "false" => return Tri::No,
            // Not a value. What is around it seems to count.
            _ => odd = true,
        }
    }
    match page.whole() {
        true => Tri::No,
        false => Tri::Unknown,
    }
}

// ---------------------------------------------------------------------------
// Language
// ---------------------------------------------------------------------------

fn simple(name: &str) -> bool {
    let part = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric());
    name.split('-').all(part)
}

/// The argument of `:lang()`, if it is one that every browser knows: a name
/// without quotes. Some know no lists and no `*`.
pub(crate) fn language_name(argument: &str) -> Option<&str> {
    let name = argument.trim_matches([' ', '\n', '\t']);
    (simple(name) && name.starts_with(|c: char| c.is_ascii_alphabetic())).then_some(name)
}

/// Does `:lang(name)` match?
pub(crate) fn language(page: &Page, node: usize, name: &str) -> Tri {
    let Some(have) = spoken(page, node) else {
        return Tri::Unknown;
    };
    if have.is_empty() {
        return Tri::No;
    }
    if !simple(have) {
        return Tri::Unknown;
    }
    let (have, name) = (have.to_ascii_lowercase(), name.to_ascii_lowercase());
    let starts = have
        .strip_prefix(&name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'));
    if starts {
        return Tri::Yes;
    }
    // `de-DE` in `de-Latn-DE`: in some browsers.
    let mut have = have.split('-');
    let mut name = name.split('-');
    let mut skipped = have.next() == name.next();
    for want in name {
        skipped &= loop {
            match have.next() {
                Some(part) if part == want => break true,
                Some(part) if part.len() > 1 => {}
                _ => break false,
            }
        };
    }
    if skipped { Tri::Unknown } else { Tri::No }
}

fn spoken(page: &Page, node: usize) -> Option<&str> {
    for x in std::iter::once(node).chain(page.above(node)) {
        let e = &page.nodes[x].element;
        // Counts in SVG, or in other browsers, or not.
        if e.attrs.iter().any(|a| a.0.eq_ignore_ascii_case("xml:lang")) {
            return None;
        }
        match attribute(e, "lang") {
            Some(Some(value)) => return value,
            Some(None) => {}
            None if page.language.is_some() => {}
            None => return None,
        }
    }
    // The server can say it, too.
    page.language.as_deref()
}

// ---------------------------------------------------------------------------
// Direction
// ---------------------------------------------------------------------------

/// Is the direction of an element from right to left?
pub(crate) fn right_to_left(page: &Page, node: usize) -> Tri {
    let n = &page.nodes[node];
    let around = direction(page, node);
    let own = attribute(&n.element, "dir").flatten().flatten();
    let valid = |v: &str| {
        ["ltr", "rtl", "auto"]
            .iter()
            .any(|d| v.eq_ignore_ascii_case(d))
    };
    // A field for telephone numbers is from left to right by itself, in some
    // browsers whatever is around it.
    let number = n.tag() == Some("input")
        && !own.is_some_and(valid)
        && kind(&n.element).is_none_or(|k| k == "tel");
    match number && around == Tri::Yes {
        true => Tri::Unknown,
        false => around,
    }
}

fn direction(page: &Page, node: usize) -> Tri {
    for x in std::iter::once(node).chain(page.above(node)) {
        let n = &page.nodes[x];
        let e = &n.element;
        let Some(tag) = n.tag() else {
            return Tri::Unknown;
        };
        let Some(value) = attribute(e, "dir") else {
            return Tri::Unknown;
        };
        let value = match value {
            None if tag == "bdi" => "auto".to_string(),
            None => continue,
            Some(None) => return Tri::Unknown,
            Some(Some(v)) => v.to_ascii_lowercase(),
        };
        if foreign(page, x) {
            return Tri::Unknown;
        }
        return match value.as_str() {
            "ltr" => Tri::No,
            "rtl" => Tri::Yes,
            // What is entered counts.
            "auto" if matches!(tag, "input" | "textarea" | "slot") => Tri::Unknown,
            "auto" => n.auto.unwrap_or(Tri::Unknown),
            _ if tag == "bdi" => Tri::Unknown,
            _ => continue,
        };
    }
    match page.whole() {
        true => Tri::No,
        false => Tri::Unknown,
    }
}

/// It cannot be said.
struct Open;

/// Work out what `dir=auto` means everywhere. Each element is looked at for the
/// nearest one around it only.
pub(crate) fn directions(page: &mut Page) {
    for i in 0..page.nodes.len() {
        let n = &page.nodes[i];
        let auto = |v: &str| v.eq_ignore_ascii_case("auto");
        let asks = match attribute(&n.element, "dir") {
            Some(None) => n.tag() == Some("bdi"),
            Some(Some(Some(v))) => auto(v),
            _ => false,
        };
        if asks {
            page.nodes[i].auto = Some(match first_strong(page, i) {
                Ok(found) => yes(found.unwrap_or(false)),
                Err(Open) => Tri::Unknown,
            });
        }
    }
}

/// Is the first letter that has a direction from right to left? Not counting
/// what is in elements with a direction of their own.
fn first_strong(page: &Page, node: usize) -> Result<Option<bool>, Open> {
    let n = &page.nodes[node];
    let mut strong = n.strong.iter().peekable();
    for i in 0..=n.children.len() {
        if let Some((_, right)) = strong.next_if(|s| s.0 == i) {
            return right.map(Some).ok_or(Open);
        }
        let Some(child) = n.children.get(i) else {
            break;
        };
        let c = &page.nodes[*child];
        match c.tag() {
            Some("bdi" | "script" | "style" | "textarea" | "input") => continue,
            // Their text is not read.
            Some("svg" | "math" | "slot" | "title" | "xmp" | "iframe" | "noscript") => {
                return Err(Open);
            }
            Some("noembed" | "noframes") | None => return Err(Open),
            Some(tag) if tag.contains('-') => return Err(Open),
            _ => {}
        }
        match attribute(&c.element, "dir") {
            Some(None) => {}
            Some(Some(Some(v)))
                if ["ltr", "rtl", "auto"].contains(&v.to_ascii_lowercase().as_str()) =>
            {
                continue;
            }
            _ => return Err(Open),
        }
        if let Some(found) = first_strong(page, *child)? {
            return Ok(Some(found));
        }
    }
    match n.complete {
        true => Ok(None),
        false => Err(Open),
    }
}

/// The first letter with a direction in some text, as it is written in HTML: is
/// it from right to left? `Some(None)` if this cannot be said.
pub(crate) fn strong(text: &str) -> Option<Option<bool>> {
    let mut skip = 0;
    for (i, c) in text.char_indices() {
        let found = match c {
            _ if i < skip => continue,
            '&' => {
                let rest = &text[i + 1..];
                let neutral = ["amp;", "lt;", "gt;", "quot;", "nbsp;"];
                if let Some(n) = neutral.iter().find(|n| rest.starts_with(**n)) {
                    // The letters of the name are not letters of the text.
                    skip = i + 1 + n.len();
                    continue;
                }
                match rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '#') {
                    true => None,
                    false => continue,
                }
            }
            'a'..='z' | 'A'..='Z' | 'ª' | 'µ' | 'º' => Some(false),
            '\0'..='\u{bf}' | '×' | '÷' => continue,
            // Latin, Greek, Cyrillic, Japanese, Chinese and Korean letters.
            '\u{c0}'..='\u{2af}'
            | '\u{388}'..='\u{3ce}'
            | '\u{400}'..='\u{481}'
            | '\u{3041}'..='\u{3096}'
            | '\u{30a1}'..='\u{30fa}'
            | '\u{4e00}'..='\u{9fcc}'
            | '\u{ac00}'..='\u{d7a3}' => Some(false),
            // Hebrew and Arabic letters.
            '\u{5d0}'..='\u{5ea}' | '\u{620}'..='\u{64a}' | '\u{671}'..='\u{6d3}' => Some(true),
            // Spaces, dashes, quotation marks, and signs of currencies.
            '\u{2000}'..='\u{200a}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2030}'..='\u{205e}'
            | '\u{20a0}'..='\u{20bf}' => continue,
            _ => None,
        };
        return Some(found);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use Tri::{No, Unknown, Yes};
    use ubis_syntax::selector::parse_list;

    /// Asks about the last element.
    fn ask(body: &str, selector: &str, language: Option<&str>) -> Tri {
        let html = format!("<html><head></head>{body}</html>");
        let mut page = Page::read(&html).unwrap_or_else(|e| panic!("{body}: {e}"));
        if let Some(l) = language {
            page.speak(l);
        }
        let last = page.elements().count() - 1;
        page.matches(&parse_list(selector, None).unwrap()[0], last)
    }

    #[test]
    fn attributes_decide() {
        for (element, selector, want) in [
            ("<input required>", ":required", Yes),
            ("<input required>", ":optional", No),
            ("<input type=range required>", ":required", No),
            ("<input type=color required>", ":required", Unknown),
            ("<button></button>", ":optional", Unknown),
            ("<input>", ":read-write", Yes),
            ("<input readonly>", ":read-only", Yes),
            ("<input type=checkbox>", ":read-only", Yes),
            ("<p contenteditable></p>", ":read-write", Yes),
            ("<svg></svg>", ":read-only", Unknown),
            ("<input>", ":placeholder-shown", No),
            ("<input placeholder=x>", ":placeholder-shown", Unknown),
            ("<input>", ":checked", No),
            ("<input type=radio>", ":checked", Unknown),
            ("<progress></progress>", ":indeterminate", Yes),
            ("<progress value=0.5></progress>", ":indeterminate", No),
            ("<p></p>", ":valid", No),
            ("<input disabled>", ":invalid", No),
            ("<input required>", ":invalid", Unknown),
            ("<a href=x></a>", ":any-link", Yes),
            ("<a href=x></a>", ":visited", Unknown),
            ("<a></a>", ":link", No),
            ("<details open></details>", ":open", Yes),
            ("<p></p>", ":popover-open", No),
            ("<p></p>", ":target", No),
            ("<p></p>", ":defined", Yes),
            ("<x-y></x-y>", ":defined", Unknown),
        ] {
            let body = format!("<body>{element}</body>");
            assert_eq!(ask(&body, selector, None), want, "{element} {selector}");
        }
    }

    #[test]
    fn languages() {
        let have = |lang: &str, name: &str| {
            ask(
                &format!("<body lang=\"{lang}\"><p></p></body>"),
                &format!(":lang({name})"),
                None,
            )
        };
        for (lang, name, want) in [
            ("en-US", "en", Yes),
            ("EN-us", "en-US", Yes),
            ("en", "en-US", No),
            ("english", "en", No),
            ("", "en", No),
            // Some browsers skip parts, some know lists and quotes.
            ("de-Latn-DE", "de-DE", Unknown),
            ("en-x-a-US", "en-US", No),
            ("en_US", "en", Unknown),
            ("en", "de, en", Unknown),
            ("en", "'en'", Unknown),
        ] {
            assert_eq!(have(lang, name), want, "{lang} {name}");
        }
        let body = "<body><p></p></body>";
        assert_eq!(ask(body, ":lang(en)", None), Unknown);
        assert_eq!(ask(body, ":lang(en)", Some("en")), Yes);
        assert_eq!(ask(body, ":lang(en)", Some("")), No);
        let body = "<body lang=de><p></p></body>";
        assert_eq!(ask(body, ":lang(en)", Some("en")), No);
    }

    #[test]
    fn directions_from_attributes_and_text() {
        for (body, want) in [
            ("<body><p>א</p></body>", No),
            ("<body dir=RTL><p dir=foo></p></body>", Yes),
            ("<body dir=rtl><input type=tel></body>", Unknown),
            ("<body><p dir=auto>1 .א</p></body>", Yes),
            ("<body dir=rtl><p dir=auto></p></body>", No),
            ("<body><p dir=auto>a א</p></body>", No),
            ("<body><p dir=auto>&nbsp;א</p></body>", Yes),
            ("<body><p dir=auto>&rlm;a</p></body>", Unknown),
            ("<body><bdi>א</bdi></body>", Yes),
            ("<body><input dir=auto value=א></body>", Unknown),
            ("<body dir=rtl><svg></svg></body>", Yes),
            ("<body dir=auto><i dir=ltr>a</i><b>א</b></body>", Yes),
            ("<body dir=auto>א<b>a</b></body>", Yes),
            ("<body dir=auto><b>a</b>א</body>", No),
        ] {
            assert_eq!(ask(body, ":dir(rtl)", None), want, "{body}");
        }
        assert_eq!(strong(&"&nbsp;".repeat(100_000)), None);
    }
}
