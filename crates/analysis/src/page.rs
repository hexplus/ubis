//! The elements around a described element, and reading them from HTML.
//!
//! The reader is not a browser's. Browsers repair what is wrong or left out,
//! and move elements while they do. Here such HTML is an error, so that what is
//! read is what a browser makes of it; `tests/browser/page.test.mjs` compares.

use crate::explain::Element;
use crate::matching::{camel, is_state, matches};
use crate::states::{directions, strong};
use ubis_cascade::Tri;
use ubis_cascade::selector::{Complex, Simple};
use ubis_syntax::LineIndex;
use ubis_syntax::selector::parse_list;

/// Parents come before their children.
#[derive(Clone, Debug)]
pub struct Page {
    pub(crate) nodes: Vec<Node>,
    /// The element that is asked about.
    pub(crate) subject: usize,
    /// The language, where no `lang` says it.
    pub(crate) language: Option<String>,
    /// A document without a doctype, for which browsers have other styles.
    pub(crate) quirks: bool,
    /// The stylesheets it loads, in order.
    pub sheets: Vec<PageSheet>,
    /// What addresses are relative to, if a `<base>` says that.
    pub base: Option<String>,
}

/// A `<style>`, or a `<link>` to a stylesheet.
#[derive(Clone, Debug, PartialEq)]
pub struct PageSheet {
    /// `None` for a `<style>`.
    pub href: Option<String>,
    /// What is in the `<style>`, after as many empty lines as there are above.
    pub text: String,
    pub media: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Node {
    /// Its own `parents` are not used.
    pub element: Element,
    /// The line in the document, or 0.
    pub line: usize,
    /// Of the outermost element: `None`. What is above that is open, unless it
    /// is `html`.
    pub parent: Option<usize>,
    /// Those that are known, in order.
    pub children: Vec<usize>,
    /// There are no other children than these.
    pub complete: bool,
    /// Is there text directly in it, if only a space?
    pub text: Option<bool>,
    /// Where text has a direction: after how many children, and if it is from
    /// right to left. `None` if that cannot be said. The first one counts.
    pub strong: Vec<(usize, Option<bool>)>,
    /// With `dir=auto`: is the element from right to left?
    pub auto: Option<Tri>,
}

/// One element and its parents. Their other children are open.
impl From<&Element> for Page {
    fn from(element: &Element) -> Page {
        let line = element.parents.iter().rev().chain([element]);
        let mut nodes: Vec<Node> = line
            .enumerate()
            .map(|(i, e)| Node {
                element: Element {
                    parents: Vec::new(),
                    ..e.clone()
                },
                parent: i.checked_sub(1),
                children: vec![i + 1],
                ..Node::default()
            })
            .collect();
        let subject = nodes.len() - 1;
        nodes[subject].children.clear();
        Page {
            nodes,
            subject,
            language: None,
            quirks: false,
            sheets: Vec::new(),
            base: None,
        }
    }
}

impl Page {
    /// A whole document, or one element with everything in it. Nothing is
    /// selected yet, so the outermost element is asked about.
    pub fn read(html: &str) -> Result<Page, String> {
        let html = html.replace("\r\n", "\n");
        let mut reader = Reader {
            src: &html,
            nodes: Vec::new(),
            open: Vec::new(),
            lines: LineIndex::new(&html),
            doctype: false,
            sheets: Vec::new(),
            base: None,
            title: None,
        };
        match reader.run() {
            Ok(()) => {
                let mut page = Page {
                    nodes: reader.nodes,
                    subject: 0,
                    language: None,
                    quirks: false,
                    sheets: reader.sheets,
                    base: reader.base,
                };
                page.quirks = page.whole() && !reader.doctype;
                directions(&mut page);
                Ok(page)
            }
            Err((at, message)) => {
                let line = LineIndex::new(&html).locate(&html, at).0;
                Err(format!("line {line}: {message}"))
            }
        }
    }

    /// The language that the server or a `<meta>` gives, which counts where no
    /// `lang` is written. Empty for none.
    pub fn speak(&mut self, language: &str) {
        self.language = Some(language.to_string());
    }

    /// Ask about the one element that matches.
    pub fn select(&mut self, selector: &str) -> Result<(), String> {
        let found = self.find(selector)?;
        let [one] = found[..] else {
            return Err(match found.len() {
                0 => format!("no element certainly matches `{selector}`"),
                n => {
                    format!(
                        "{n} elements match `{selector}`; `:nth-child()` or an ID can say which"
                    )
                }
            });
        };
        self.subject = one;
        Ok(())
    }

    /// Does this selector match an element, counted from 0 in the order of the
    /// document?
    pub fn matches(&self, selector: &Complex, element: usize) -> Tri {
        matches(selector, self, element)
    }

    /// All elements in the order of the document, how deep each is, and whether
    /// there is text directly in it.
    pub fn elements(&self) -> impl Iterator<Item = (usize, &Element, Option<bool>)> {
        let depth = |i| self.above(i).count();
        let nodes = self.nodes.iter().enumerate();
        nodes.map(move |(i, n)| (depth(i), &n.element, n.text))
    }

    /// Elements that match, whatever is still open.
    fn find(&self, selector: &str) -> Result<Vec<usize>, String> {
        let list = parse_list(selector, None)
            .map_err(|e| format!("`{selector}` cannot be used: {}", e.message))?;
        let hit = |i: &usize| list.iter().any(|s| matches(s, self, *i) == Tri::Yes);
        Ok((0..self.nodes.len()).filter(hit).collect())
    }

    /// The line of an element in the document it was read from, or 0.
    pub fn line(&self, element: usize) -> usize {
        self.nodes[element].line
    }

    /// Something that is known about the asked element.
    pub fn subject(&mut self) -> &mut Element {
        &mut self.nodes[self.subject].element
    }

    /// Put other elements into a state, as in `#menu:checked` or
    /// `.tab:not(:hover)`.
    pub fn state(&mut self, text: &str) -> Result<(), String> {
        let wrong = || format!("expected something like `#menu:checked`, got `{text}`");
        let list = parse_list(text, None).map_err(|_| wrong())?;
        let [one] = &list[..] else {
            return Err(wrong());
        };
        let mut rest = one.clone();
        let own = match rest.rest.last_mut() {
            Some((_, own)) => own,
            None => &mut rest.first,
        };
        let mut states = Vec::new();
        own.retain(|s| {
            let state = match s {
                Simple::PseudoClass(p) => Some((p, true)),
                Simple::Not(l) => match &l[..] {
                    [c] if c.rest.is_empty() && c.pseudo_element.is_none() => match &c.first[..] {
                        [Simple::PseudoClass(p)] => Some((p, false)),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            };
            let state = state.filter(|s| is_state(s.0));
            states.extend(state.map(|(p, on)| (p.clone(), on)));
            state.is_none()
        });
        if states.is_empty() || own.is_empty() {
            return Err(wrong());
        }
        let hit = |i: &usize| matches(&rest, self, *i) == Tri::Yes;
        let found: Vec<usize> = (0..self.nodes.len()).filter(hit).collect();
        if found.is_empty() {
            return Err(format!(
                "no element certainly matches `{text}` without its states"
            ));
        }
        for i in found {
            self.nodes[i].element.states.extend(states.iter().cloned());
        }
        Ok(())
    }

    /// The parents of an element, from the inside out.
    pub(crate) fn above(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.nodes[node].parent, |p| self.nodes[*p].parent)
    }

    /// Is there nothing above the outermost element?
    pub(crate) fn whole(&self) -> bool {
        self.nodes[0]
            .tag()
            .is_some_and(|t| t.eq_ignore_ascii_case("html"))
    }

    /// The known children of the same parent, the element among them, and
    /// whether these are all.
    pub(crate) fn row(&self, node: usize) -> (&[usize], bool) {
        match self.nodes[node].parent {
            Some(p) => (&self.nodes[p].children, self.nodes[p].complete),
            None => (&[0], self.whole()),
        }
    }
}

impl Node {
    pub fn tag(&self) -> Option<&str> {
        self.element.tag.as_deref()
    }
}

// ---------------------------------------------------------------------------
// HTML
// ---------------------------------------------------------------------------

fn among(list: &str, tag: &str) -> bool {
    list.split_ascii_whitespace().any(|t| t == tag)
}

const VOID: &str = "area base br col embed hr img input link meta param source track wbr";
/// Elements whose content is text, whatever it looks like. `noscript` is one
/// because pages run with scripts.
const TEXT: &str = "script style textarea title xmp iframe noembed noframes noscript";
const IN_HEAD: &str = "base link meta noscript script style template title";
/// End an open `<p>`.
const BLOCKS: &str = "address article aside blockquote center details dialog dir div dl fieldset \
    figcaption figure footer form header hgroup hr listing main menu nav ol p pre search section \
    summary table ul xmp h1 h2 h3 h4 h5 h6 li dd dt";
const HEADINGS: &str = "h1 h2 h3 h4 h5 h6";
/// What is around these does not see what is inside.
const WALLS: &str = "applet button caption html marquee object table td template th";
/// End the search for an open `<li>`; so does `search` in some browsers.
const SPECIAL: &str = "applet area article aside base basefont bgsound blockquote body br button \
    caption center col colgroup dd details dir dl dt embed fieldset figcaption figure footer form \
    frame frameset h1 h2 h3 h4 h5 h6 head header hgroup hr html iframe img input keygen li link \
    listing main marquee menu meta nav noembed noframes noscript object ol param plaintext pre \
    script section select source style summary table tbody td template textarea tfoot th \
    thead title tr track ul wbr xmp";
/// Belong in one place, and are dropped elsewhere.
const PARTS: &str = "body caption col colgroup frame head html tbody td tfoot th thead tr";
/// Not handled at all.
const ODD: &str = "frameset image plaintext";
/// Cannot be in `<svg>` or `<math>`.
const LEAVE: &str = "b big blockquote body br center code dd div dl dt em embed font h1 h2 h3 h4 h5 \
    h6 head hr i img li listing menu meta nobr ol p pre ruby s small span strong strike sub sup \
    table tt u ul var";
/// Browsers stop nesting somewhere above this.
const MAX_DEPTH: usize = 400;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Html,
    Svg,
    Math,
}

struct Open {
    tag: String,
    at: usize,
    /// Where the content starts.
    inner: usize,
    kind: Kind,
    /// `None` inside a `<template>`, whose content is not part of the page.
    node: Option<usize>,
}

struct Reader<'a> {
    src: &'a str,
    nodes: Vec<Node>,
    open: Vec<Open>,
    lines: LineIndex,
    doctype: bool,
    sheets: Vec<PageSheet>,
    base: Option<String>,
    /// Of the stylesheets that are used if several sets have one.
    title: Option<String>,
}

type Failed<T> = Result<T, (usize, String)>;

struct Tag {
    name: String,
    attrs: Vec<(String, Option<String>)>,
    closed: bool,
    end: usize,
}

impl Reader<'_> {
    fn run(&mut self) -> Failed<()> {
        let src = self.src;
        let mut i = 0;
        while i < src.len() {
            let rest = &src[i..];
            let after = rest.as_bytes().get(1).copied().unwrap_or(b' ');
            if !rest.starts_with('<') || !(after.is_ascii_alphabetic() || b"!/?".contains(&after)) {
                let first = rest.chars().next().map_or(1, char::len_utf8);
                let next = rest[first..].find('<');
                let len = next.map_or(rest.len(), |n| n + first);
                self.text(i, &rest[..len])?;
                i += len;
            } else if let Some(comment) = rest.strip_prefix("<!--") {
                let end = if comment.starts_with('>') || comment.starts_with("->") {
                    return Err((i, "this comment is empty in browsers".into()));
                } else {
                    let ends = ["-->", "--!>"].iter();
                    ends.filter_map(|e| comment.find(e).map(|p| p + e.len()))
                        .min()
                };
                i += 4 + end.ok_or((i, "this comment does not end".to_string()))?;
            } else if rest.len() > 9 && rest.as_bytes()[..9].eq_ignore_ascii_case(b"<!doctype") {
                let end = rest.find('>').filter(|_| self.nodes.is_empty());
                self.doctype = rest[9..]
                    .trim_ascii_start()
                    .get(..5)
                    .is_some_and(|n| n.eq_ignore_ascii_case("html>"));
                i += 1 + end.ok_or((i, "a doctype belongs at the beginning".to_string()))?;
            } else if after == b'!' || after == b'?' {
                return Err((i, "expected a tag".into()));
            } else if after == b'/' {
                let end = rest
                    .find('>')
                    .ok_or((i, "this tag does not end".to_string()))?;
                let name = rest[2..end].split_ascii_whitespace().next().unwrap_or("");
                match self.open.last() {
                    Some(o) if o.tag.eq_ignore_ascii_case(name) => {
                        self.open.pop();
                    }
                    Some(o) => {
                        let line = LineIndex::new(src).locate(src, o.at).0;
                        let m = format!(
                            "`</{name}>` comes before the end of `<{}>` from line {line}; write all end tags",
                            o.tag
                        );
                        return Err((i, m));
                    }
                    None => return Err((i, format!("`</{name}>` ends nothing"))),
                }
                i += end + 1;
            } else {
                i = self.element(i)?;
            }
        }
        match self.open.last() {
            Some(o) => Err((o.at, format!("`<{}>` has no end tag", o.tag))),
            None if self.nodes.is_empty() => Err((0, "there is no element in it".into())),
            None => Ok(()),
        }
    }

    fn text(&mut self, at: usize, text: &str) -> Failed<()> {
        let blank = text.chars().all(|c| c.is_ascii_whitespace());
        let Some(open) = self.open.last() else {
            return match blank {
                true => Ok(()),
                false => Err((at, "this text is not in an element".into())),
            };
        };
        if !blank
            && open.kind == Kind::Html
            && among("html head table thead tbody tfoot tr colgroup", &open.tag)
        {
            return Err((at, format!("browsers move text out of `<{}>`", open.tag)));
        }
        if let Some(n) = open.node {
            // Spaces around `<head>` and `<body>` do not stay where they are,
            // and the first line of a `<pre>` is left out if it is empty.
            let first = among("pre listing", &open.tag) && text == "\n" && at == open.inner;
            let open_end = open.kind == Kind::Html && among("html body template", &open.tag);
            if !first && !open_end {
                self.nodes[n].text = Some(true);
            }
            let node = &mut self.nodes[n];
            let at = node.children.len();
            if node.strong.last().is_none_or(|s| s.0 != at) {
                node.strong.extend(strong(text).map(|right| (at, right)));
            }
        }
        Ok(())
    }

    fn tag(&self, start: usize) -> Failed<Tag> {
        let (src, b) = (self.src, self.src.as_bytes());
        let unfinished = || (start, "this tag does not end".to_string());
        let space = |c: u8| c.is_ascii_whitespace();
        let run = |mut i: usize, stop: &dyn Fn(u8) -> bool| {
            while b.get(i).is_some_and(|c| !stop(*c)) {
                i += 1;
            }
            i
        };
        let mut i = run(start + 1, &|c| space(c) || c == b'/' || c == b'>');
        let mut tag = Tag {
            name: src[start + 1..i].to_string(),
            attrs: Vec::new(),
            closed: false,
            end: 0,
        };
        loop {
            let before = i;
            i = run(i, &|c| !space(c) && c != b'/');
            if *b.get(i).ok_or_else(unfinished)? == b'>' {
                tag.closed = i > before && b[i - 1] == b'/';
                tag.end = i + 1;
                return Ok(tag);
            }
            let from = i;
            i = run(i + 1, &|c| space(c) || b"/>=".contains(&c));
            let name = src
                .get(from..i)
                .ok_or((from, "expected the name of an attribute".to_string()))?;
            let equals = run(i, &|c| !space(c));
            let mut value = "";
            if b.get(equals) == Some(&b'=') {
                i = run(equals + 1, &|c| !space(c));
                match *b.get(i).ok_or_else(unfinished)? {
                    q @ (b'"' | b'\'') => {
                        let end = run(i + 1, &|c| c == q);
                        value = src.get(i + 1..end).ok_or_else(unfinished)?;
                        i = end + 1;
                    }
                    b'>' => {}
                    _ => {
                        let end = run(i, &|c| space(c) || c == b'>');
                        value = &src[i..end];
                        i = end;
                    }
                }
            }
            // The first one counts.
            if !tag.attrs.iter().any(|a| a.0.eq_ignore_ascii_case(name)) {
                tag.attrs.push((name.to_string(), unescape(value)));
            }
        }
    }

    /// The start tag at `at`, and what is in the element if that is only text.
    fn element(&mut self, at: usize) -> Failed<usize> {
        let mut tag = self.tag(at)?;
        let lower = tag.name.to_ascii_lowercase();
        let kind = match self.open.last() {
            Some(o) if o.kind == Kind::Svg && !among("foreignObject desc title", &o.tag) => {
                Kind::Svg
            }
            Some(o) if o.kind == Kind::Math && !among("mi mo mn ms mtext", &o.tag) => Kind::Math,
            _ => match lower.as_str() {
                "svg" => Kind::Svg,
                "math" => Kind::Math,
                _ => Kind::Html,
            },
        };
        // Names such as `viewBox` are only in SVG.
        let kept = |name: &str| kind == Kind::Svg && camel(name);
        if !kept(&tag.name) {
            tag.name = lower;
        }
        for a in tag.attrs.iter_mut().filter(|a| !kept(&a.0)) {
            a.0.make_ascii_lowercase();
        }
        self.placed(at, &tag.name, kind).map_err(|m| (at, m))?;
        if self.open.len() >= MAX_DEPTH {
            return Err((at, "this is nested too deeply".into()));
        }
        let dropped = self
            .open
            .iter()
            .any(|o| (o.tag == "template" && o.kind == Kind::Html) || o.node.is_none());
        // Browsers add one that is missing.
        if tag.name == "body"
            && let Some(Open {
                tag: t,
                node: Some(p),
                ..
            }) = self.open.last()
            && t == "html"
            && self.nodes[*p].children.is_empty()
        {
            let p = *p;
            self.add(Some(p), "head", Vec::new(), at)?;
        }
        if !dropped && among("link style base", &tag.name) {
            self.sheet(&tag);
        }
        let node = if dropped {
            None
        } else {
            let parent = self.open.last().and_then(|o| o.node);
            Some(self.add(parent, &tag.name, tag.attrs, at)?)
        };
        let ends = if kind == Kind::Html {
            among(VOID, &tag.name)
        } else {
            tag.closed
        };
        if ends {
            return Ok(tag.end);
        }
        if kind == Kind::Html && among(TEXT, &tag.name) {
            let b = self.src.as_bytes();
            let rest = &b[tag.end..];
            let close = format!("</{}", tag.name).into_bytes();
            let found = rest
                .windows(close.len())
                .position(|w| w.eq_ignore_ascii_case(&close));
            let text = found.map(|f| &self.src[tag.end..tag.end + f]);
            let end = found.and_then(|f| rest[f..].iter().position(|c| *c == b'>').map(|e| f + e));
            let (Some(text), Some(end)) = (text, end) else {
                return Err((at, format!("`<{}>` has no end tag", tag.name)));
            };
            if tag.name == "script" && text.contains("<!--") {
                return Err((at, "scripts with `<!--` are not supported here".into()));
            }
            if let Some(n) = node {
                // A `<textarea>` leaves out its first line if that is empty.
                let first = tag.name == "textarea" && text == "\n";
                self.nodes[n].text = Some(!first && !text.is_empty());
            }
            return Ok(tag.end + end + 1);
        }
        self.open.push(Open {
            tag: tag.name,
            at,
            inner: tag.end,
            kind,
            node,
        });
        Ok(tag.end)
    }

    /// A stylesheet, or what its address is relative to.
    fn sheet(&mut self, tag: &Tag) {
        let get = |name: &str| {
            let found = tag.attrs.iter().find(|a| a.0 == name)?;
            // With something in it that is not understood, no file has it.
            Some(found.1.clone().unwrap_or_else(|| "?".into()))
        };
        if tag.name == "base" {
            if self.base.is_none() {
                self.base = get("href");
            }
            return;
        }
        let kind = get("type").unwrap_or_default();
        if !kind.is_empty() && !kind.eq_ignore_ascii_case("text/css") {
            return;
        }
        let mut sheet = PageSheet {
            href: None,
            text: String::new(),
            media: get("media").unwrap_or_default(),
        };
        if tag.name == "link" {
            let rel = get("rel").unwrap_or_default().to_ascii_lowercase();
            let href = get("href").unwrap_or_default();
            if !among(&rel, "stylesheet")
                || among(&rel, "alternate")
                || get("disabled").is_some()
                || href.is_empty()
            {
                return;
            }
            sheet.href = Some(href);
        } else {
            let rest = &self.src[tag.end..];
            let lower = rest.to_ascii_lowercase();
            let text = &rest[..lower.find("</style").unwrap_or(rest.len())];
            let above = self.lines.locate(self.src, tag.end).0 - 1;
            sheet.text = "\n".repeat(above) + text;
        }
        let title = get("title").filter(|t| !t.is_empty());
        if let Some(title) = title {
            // Of several sets of styles, a page has the first.
            if *self.title.get_or_insert(title.clone()) != title {
                return;
            }
        }
        self.sheets.push(sheet);
    }

    fn add(
        &mut self,
        parent: Option<usize>,
        tag: &str,
        attrs: Vec<(String, Option<String>)>,
        at: usize,
    ) -> Failed<usize> {
        let mut element = Element {
            tag: Some(tag.to_string()),
            exact: true,
            closed: true,
            ..Element::default()
        };
        for (name, value) in attrs {
            if name.eq_ignore_ascii_case("class") {
                let value = value.as_ref().ok_or((
                    at,
                    "write the characters of `class` instead of names such as `&auml;`".to_string(),
                ))?;
                element.classes = value.split_ascii_whitespace().map(str::to_string).collect();
            }
            if value.is_none() {
                element.unclear.push(name.clone());
            }
            element.attrs.push((name, value.unwrap_or_default()));
        }
        let i = self.nodes.len();
        self.nodes.push(Node {
            element,
            line: self.lines.locate(self.src, at).0,
            parent,
            children: Vec::new(),
            complete: true,
            text: (tag != "html" && tag != "body").then_some(false),
            strong: Vec::new(),
            auto: None,
        });
        if let Some(p) = parent {
            self.nodes[p].children.push(i);
        }
        Ok(i)
    }

    /// Does a browser leave an element of this name where it is written?
    fn placed(&self, at: usize, tag: &str, kind: Kind) -> Result<(), String> {
        let Some(last) = self.open.last() else {
            return if self.nodes.is_empty() {
                Ok(()) // part of a page
            } else {
                Err("there has to be one element around everything".into())
            };
        };
        let parent = last.tag.as_str();
        if tag == "annotation-xml" {
            return Err(format!("`<{tag}>` is not supported here"));
        }
        if kind != Kind::Html {
            let leaves = last.kind == kind && among(LEAVE, &tag.to_ascii_lowercase());
            if leaves || (last.kind != kind && among("select option optgroup", parent)) {
                return Err(format!("browsers do not leave `<{tag}>` in `<{parent}>`"));
            }
            if last.kind != Kind::Html {
                return Ok(());
            }
        }
        if among(ODD, tag) || (tag.contains(['<', '"', '\'', '=']) && at > 0) {
            return Err(format!("`<{tag}>` is not supported here"));
        }
        let of = |list: &str| match among(list, tag) {
            true => Ok(()),
            false => Err(format!("browsers do not leave `<{tag}>` in `<{parent}>`")),
        };
        match parent {
            _ if last.kind != Kind::Html => {}
            "template" => return Ok(()),
            "html" => {
                let node = last.node.map(|n| &self.nodes[n].children);
                let have = |t: &str| {
                    node.is_some_and(|c| c.iter().any(|c| self.nodes[*c].tag() == Some(t)))
                };
                if have("body") || (tag == "head" && have("head")) {
                    return Err(format!("`<{tag}>` cannot be here"));
                }
                return of("head body")
                    .map_err(|_| format!("write `<head>` or `<body>` around `<{tag}>`"));
            }
            "head" => return of(IN_HEAD),
            "table" if among("tr td th", tag) => {
                return Err(format!(
                    "browsers add a `<tbody>` around `<{tag}>`; write it"
                ));
            }
            "table" => return of("caption colgroup thead tbody tfoot script style template"),
            "colgroup" => return of("col template"),
            "thead" | "tbody" | "tfoot" => return of("tr script style template"),
            "tr" => return of("td th script style template"),
            // Newer browsers allow more.
            "select" => return of("option optgroup hr script template"),
            "optgroup" => return of("option script template"),
            "option" => return of("script template"),
            _ => {}
        }
        if among(PARTS, tag) {
            return of("");
        }
        let ends = |t: &str| Err(format!("browsers end `<{t}>` before `<{tag}>`"));
        // From the inside out, up to a wall.
        let mut seen = self.open.iter().rev().take_while(|o| {
            !among(WALLS, &o.tag) && (o.kind == Kind::Html || among("svg math", &o.tag))
        });
        if among(BLOCKS, tag) && seen.any(|o| o.tag == "p") {
            return ends("p");
        }
        if among(HEADINGS, tag) && among(HEADINGS, parent) {
            return ends(parent);
        }
        if among("li dd dt", tag) {
            let items = if tag == "li" { "li" } else { "dd dt" };
            for o in self.open.iter().rev() {
                if among(items, &o.tag) {
                    return ends(&o.tag);
                }
                if among(SPECIAL, &o.tag) || o.kind != Kind::Html {
                    break;
                }
            }
        }
        if among("rb rt rtc rp", tag) && among("rb rt rp rtc p li dd dt", parent) {
            return ends(parent);
        }
        // More than needed: some of these are allowed further inside.
        if among("a button form nobr", tag) && self.open.iter().any(|o| o.tag == tag) {
            return ends(tag);
        }
        Ok(())
    }
}

/// The value of an attribute. `None` when it has names of characters in it that
/// are not known here.
fn unescape(value: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p + 1..];
        let len = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '#')
            .unwrap_or(rest.len());
        let (name, end) = (&rest[..len], rest[len..].chars().next());
        if name.is_empty() || (end == Some('=') && !name.starts_with('#')) {
            out.push('&');
            continue;
        }
        if end != Some(';') {
            return None; // some names count without it
        }
        let number = name
            .strip_prefix('#')
            .map(|n| match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => n.parse(),
            });
        out.push(match (name, number) {
            ("amp", _) => '&',
            ("lt", _) => '<',
            ("gt", _) => '>',
            ("quot", _) => '"',
            ("apos", _) => '\'',
            ("nbsp", _) => '\u{a0}',
            // Some of the others stand for something else.
            (_, Some(Ok(n @ (32..=126 | 160..=0xd7ff)))) => char::from_u32(n)?,
            _ => return None,
        });
        rest = &rest[len + 1..];
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tags with their children in parentheses.
    fn show(html: &str) -> String {
        fn one(p: &Page, i: usize) -> String {
            let n = &p.nodes[i];
            let inner: Vec<_> = n.children.iter().map(|c| one(p, *c)).collect();
            let text = if n.text == Some(true) { "*" } else { "" };
            let tag = n.tag().unwrap_or("");
            match inner.is_empty() {
                true => format!("{tag}{text}"),
                false => format!("{tag}{text}({})", inner.join(" ")),
            }
        }
        match Page::read(html) {
            Ok(p) => one(&p, 0),
            Err(e) => e,
        }
    }

    #[test]
    fn reads_what_browsers_leave_alone() {
        for (html, want) in [
            ("<p>a<b></b></p>", "p*(b)"),
            (
                "<!DOCTYPE html>\n<html lang=en>\n<body>\n<p>a</p></body>\n</html>\n",
                "html(head body(p*))",
            ),
            (
                "<html><head><title>a<b></title><meta charset=x></head><body></body></html>",
                "html(head(title* meta) body)",
            ),
            (
                "<ul><li>a<ul><li>b</li></ul></li><li></li></ul>",
                "ul(li*(ul(li*)) li)",
            ),
            (
                "<table><tbody><tr><td><p>é</p></td></tr></tbody></table>",
                "table(tbody(tr(td(p*))))",
            ),
            ("<tr><td></td></tr>", "tr(td)"),
            ("<DIV><br/><INPUT disabled></DIV>", "div(br input)"),
            (
                "<svg viewBox='0 0 1 1'><g/><title>a</title><foreignObject><div></div></foreignObject></svg>",
                "svg(g title* foreignObject(div))",
            ),
            (
                "<div><template><tr></tr></template><i></i></div>",
                "div(template i)",
            ),
            ("<p>a < b && c <3</p>", "p*"),
            ("<div><!-- <p> --></div>", "div"),
            ("<pre>\n</pre>", "pre"),
            ("<select><option>a</option></select>", "select(option*)"),
            ("<div><button><p></p></button></div>", "div(button(p))"),
        ] {
            assert_eq!(show(html), want, "{html}");
        }
    }

    #[test]
    fn whatever_browsers_change_is_an_error() {
        for (html, want) in [
            ("", "line 1: there is no element in it"),
            ("a<p></p>", "line 1: this text is not in an element"),
            (
                "<i></i><i></i>",
                "line 1: there has to be one element around everything",
            ),
            (
                "<ul>\n<li>a\n<li>b</ul>",
                "line 3: browsers end `<li>` before `<li>`",
            ),
            (
                "<p><b>a</p></b>",
                "line 1: `</p>` comes before the end of `<b>` from line 1; write all end tags",
            ),
            ("<p>a", "line 1: `<p>` has no end tag"),
            ("</p>", "line 1: `</p>` ends nothing"),
            (
                "<p><div></div></p>",
                "line 1: browsers end `<p>` before `<div>`",
            ),
            (
                "<p><b><ul></ul></b></p>",
                "line 1: browsers end `<p>` before `<ul>`",
            ),
            (
                "<table><tr></tr></table>",
                "line 1: browsers add a `<tbody>` around `<tr>`; write it",
            ),
            (
                "<table><tbody>a</tbody></table>",
                "line 1: browsers move text out of `<tbody>`",
            ),
            (
                "<div><td></td></div>",
                "line 1: browsers do not leave `<td>` in `<div>`",
            ),
            (
                "<a><b><a></a></b></a>",
                "line 1: browsers end `<a>` before `<a>`",
            ),
            (
                "<select><b></b></select>",
                "line 1: browsers do not leave `<b>` in `<select>`",
            ),
            (
                "<html><p></p></html>",
                "line 1: write `<head>` or `<body>` around `<p>`",
            ),
            (
                "<svg><div></div></svg>",
                "line 1: browsers do not leave `<div>` in `<svg>`",
            ),
            ("<style>a", "line 1: `<style>` has no end tag"),
            ("<p a='b", "line 1: this tag does not end"),
            ("<!-- a", "line 1: this comment does not end"),
        ] {
            assert_eq!(show(html), want, "{html}");
        }
        for html in [
            "<i ".repeat(9000),
            "<i>".repeat(9000),
            "<!--".repeat(9000),
            "<é".into(),
        ] {
            show(&html);
        }
    }

    #[test]
    fn attributes() {
        let p = Page::read(
            "<i CLASS=' a  b' id=x data-a='&lt;&#39;&amp;' HREF=/?a&b=1 title='&hellip;' hidden ID=y>é</i>",
        )
        .unwrap();
        let e = &p.nodes[0].element;
        assert_eq!(e.classes, ["a", "b"]);
        let attrs: Vec<_> = e.attrs.iter().map(|a| format!("{}={}", a.0, a.1)).collect();
        assert_eq!(attrs[..3], ["class= a  b", "id=x", "data-a=<'&"]);
        assert_eq!(attrs[3..], ["href=/?a&b=1", "title=", "hidden="]);
        assert_eq!(e.unclear, ["title"]);
    }

    #[test]
    fn stylesheets() {
        let html = "<html><head><link rel='Stylesheet' href='a.css?x&amp;y'>\n\
             <link rel='alternate stylesheet' title=x href=b.css><link rel=icon href=c>\n\
             <style media=print>p{}</style><link rel=stylesheet title=m href=d.css>\
             <style type='text/less'>x</style><link rel=stylesheet title=n href=e.css></head>\
             <body><template><style>i{}</style></template><style>b{}</style></body></html>";
        let p = Page::read(html).unwrap();
        let all: Vec<_> = p
            .sheets
            .iter()
            .map(|s| (s.href.as_deref().unwrap_or(&s.text), &*s.media))
            .collect();
        let want = [
            ("a.css?x&y", ""),
            ("\n\np{}", "print"),
            ("d.css", ""),
            ("\n\nb{}", ""),
        ];
        assert_eq!(all, want);
    }

    #[test]
    fn selecting() {
        let html = "<div><i class=a></i><i class=a></i><input id=b></div>";
        let mut p = Page::read(html).unwrap();
        assert!(p.select(".a").unwrap_err().starts_with("2 elements match"));
        assert!(p.select(".z").is_err() && p.select("i:hover").is_err() && p.select("!").is_err());
        p.select("i:nth-child(2)").unwrap();
        assert_eq!(p.subject, 2);
        p.select("i + input").unwrap();
        assert_eq!(p.subject, 3);
        p.state("#b:checked:not(:disabled)").unwrap();
        let states = [
            ("checked".to_string(), true),
            ("disabled".to_string(), false),
        ];
        assert_eq!(p.nodes[3].element.states, states);
        for bad in [":checked", "#b", ".z:checked", "#b:nope", "#b:checked, i"] {
            assert!(p.state(bad).is_err(), "{bad}");
        }
    }
}
