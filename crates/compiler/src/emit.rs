//! Model to CSS. Output is a pure function of the inputs and options.
//!
//! Precedence of what is emitted (docs/language.md, "Emitted CSS"):
//! every recipe condition sits inside `:where()`, so a base rule, a variant
//! and a compound variant all have the specificity of one class and are
//! ordered by position alone.

use crate::manifest::group_file;
use crate::model::*;
use crate::names::{Names, escape};
use crate::{Options, Origin, Pruned, Sheet, urls::rebase};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use ubis_analysis::Source;
use ubis_syntax::{Item, Kind, LineIndex, Span, lex, selector::parse_list};

pub struct Emitted {
    pub sheet: Sheet,
    /// Keyed by the offset of the declaration in the sheet.
    pub origins: HashMap<usize, Origin>,
    /// As [`crate::Compilation::extra`].
    pub extra: HashSet<usize>,
}

/// One sheet, or with `groups` a first one with everything but the recipes,
/// and one for each group.
pub fn emit(
    model: &Model,
    names: &Names,
    sources: &[Source],
    options: &Options,
    pruned: Option<&Pruned>,
    groups: Option<&[Option<usize>]>,
) -> Vec<Emitted> {
    let mut w = Writer {
        sources,
        options,
        pruned,
        to: options.out_dir.clone(),
        lines: sources.iter().map(|s| LineIndex::new(&s.text)).collect(),
        css: String::new(),
        line: 0,
        line_start: 0,
        indent: 0,
        marks: Vec::new(),
        origins: HashMap::new(),
        extra: HashSet::new(),
        recipe: None,
        slot: false,
        deep: false,
    };
    let left: Vec<usize> = model
        .order
        .iter()
        .copied()
        .filter(|r| !pruned.is_some_and(|p| p.recipes.contains(r)))
        .collect();
    w.head(model);
    if let (Some(_), Some(layer)) = (groups, &options.layer) {
        // Its place among the layers must not depend on what loads first.
        w.push(&format!("@layer {layer};\n"));
    }
    w.definitions(model);
    if groups.is_none() {
        w.recipes(model, names, &left);
    }
    for at in &model.plain {
        w.verbatim(*at);
    }
    let mut out = vec![w.finish("ubis.css".into())];
    if let Some(groups) = groups {
        let mut members: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for r in left {
            if let Some(g) = groups[r] {
                members.entry(group_file(model, g)).or_default().push(r);
            }
        }
        w.to = options.out_dir.as_ref().map(|d| d.join("recipes"));
        for (path, list) in members {
            w.head(model);
            w.recipes(model, names, &list);
            out.push(w.finish(path));
        }
    }
    out
}

struct Writer<'a> {
    sources: &'a [Source],
    options: &'a Options,
    pruned: Option<&'a Pruned>,
    /// The directory of the sheet.
    to: Option<PathBuf>,
    lines: Vec<LineIndex>,
    css: String,
    line: usize,
    line_start: usize,
    indent: usize,
    marks: Vec<Mark>,
    origins: HashMap<usize, Origin>,
    extra: HashSet<usize>,
    recipe: Option<usize>,
    slot: bool,
    /// Writing what is there already, for roots in roots in roots.
    deep: bool,
}

struct Mark {
    line: usize,
    column: usize,
    source: usize,
    /// 0-based.
    source_line: usize,
    source_column: usize,
}

impl Writer<'_> {
    /// The sheet so far; what follows goes into another.
    fn finish(&mut self, path: String) -> Emitted {
        (self.line, self.line_start) = (0, 0);
        let mut marks = std::mem::take(&mut self.marks);
        let used: BTreeSet<usize> = marks.iter().map(|m| m.source).collect();
        let sources: Vec<usize> = used.into_iter().collect();
        for m in &mut marks {
            m.source = sources.partition_point(|s| *s < m.source);
        }
        Emitted {
            sheet: Sheet {
                path,
                css: std::mem::take(&mut self.css),
                mappings: encode(&marks),
                sources,
            },
            origins: std::mem::take(&mut self.origins),
            extra: std::mem::take(&mut self.extra),
        }
    }

    fn head(&mut self, model: &Model) {
        for at in &model.head {
            self.verbatim(*at);
        }
    }

    /// Tokens and themes.
    fn definitions(&mut self, model: &Model) {
        if !model.tokens.is_empty() {
            self.block(":root", None, |w| {
                model.tokens.iter().for_each(|t| w.token(t))
            });
        }
        for t in &model.themes {
            let attr = "data-ubis-theme";
            let body = |w: &mut Self| {
                t.tokens.iter().for_each(|t| w.token(t));
                t.dependents.iter().for_each(|i| w.token(&model.tokens[*i]));
            };
            if let Some(media) = &t.media {
                self.block(&format!("@media {media}"), Some(t.at), |w| {
                    w.block(&format!(":root:not([{attr}])"), Some(t.at), body);
                });
            }
            self.block(&format!("[{attr}=\"{}\"]", t.name), Some(t.at), body);
        }
    }

    fn recipes(&mut self, model: &Model, names: &Names, list: &[usize]) {
        let all = |w: &mut Self| {
            for &i in list {
                w.recipe = Some(i);
                w.recipe(names, i, &model.recipes[i]);
            }
            w.recipe = None;
        };
        match &self.options.layer {
            Some(l) if !list.is_empty() => self.block(&format!("@layer {l}"), None, all),
            _ => all(self),
        }
    }

    fn push(&mut self, text: &str) {
        for (i, _) in text.match_indices('\n') {
            self.line += 1;
            self.line_start = self.css.len() + i + 1;
        }
        self.css.push_str(text);
    }

    fn start_line(&mut self) {
        let pad = "  ".repeat(self.indent);
        self.push(&pad);
    }

    fn mark(&mut self, at: At) {
        let src = &self.sources[at.source].text;
        let (line, column) = self.lines[at.source].locate(src, at.span.start);
        self.marks.push(Mark {
            line: self.line,
            column: self.css[self.line_start..].encode_utf16().count(),
            source: at.source,
            source_line: line - 1,
            source_column: column - 1,
        });
    }

    fn block(&mut self, head: &str, at: Option<At>, body: impl FnOnce(&mut Self)) {
        self.start_line();
        if let Some(at) = at {
            self.mark(at);
        }
        self.push(head);
        self.push(" {\n");
        self.indent += 1;
        body(self);
        self.indent -= 1;
        self.start_line();
        self.push("}\n");
    }

    /// Source text with relative URLs adjusted to the output location.
    fn text(&self, at: At) -> String {
        let s = &self.sources[at.source];
        let text = at.span.of(&s.text);
        let Some(to) = &self.to else {
            return text.to_string();
        };
        let from = Path::new(&s.path).parent().unwrap_or(Path::new(""));
        let mut out = String::new();
        let mut done = 0;
        for (span, new) in rebase(text, from, to) {
            out.push_str(&text[done..span.start]);
            out.push_str(&new);
            done = span.end;
        }
        out + &text[done..]
    }

    fn verbatim(&mut self, at: At) {
        self.start_line();
        self.mark(at);
        let text = self.text(at);
        self.push(&text);
        // `@layer a` may end with the file, but here more follows.
        let end = lex(&text).tokens.pop().map(|t| t.kind);
        if text.starts_with('@') && !matches!(end, Some(Kind::Semicolon | Kind::Close('}'))) {
            self.push(";");
        }
        self.push("\n");
    }

    fn declaration(&mut self, name: &str, value: At, important: bool, at: At) {
        self.start_line();
        self.mark(at);
        self.origins.insert(
            self.css.len(),
            Origin {
                recipe: self.recipe,
                slot: self.slot,
                source: at.source,
                span: at.span,
            },
        );
        if self.deep {
            self.extra.insert(self.css.len());
        }
        let value = self.text(value);
        let bang = if important { " !important" } else { "" };
        // The parser has resolved escapes in the name.
        self.push(&format!("{}: {value}{bang};\n", escape(name)));
    }

    fn token(&mut self, t: &Token) {
        self.declaration(&t.name, t.value, false, t.at);
    }

    fn recipe(&mut self, names: &Names, index: usize, r: &Recipe) {
        let root = names.root(r);
        let conditions: Vec<Option<String>> = r
            .variants
            .iter()
            .map(|v| {
                let left_out = self.pruned.is_some_and(|p| !p.reachable(index, v));
                (!left_out).then(|| {
                    let axes = v.when.iter().filter_map(|(name, values)| {
                        let axis = r.axes.iter().find(|a| a.name == *name)?;
                        Some(names.condition(index, axis, values))
                    });
                    axes.collect()
                })
            })
            .collect();
        // Variants whose slots need to be told about the root.
        let flagged = |i: usize| {
            let slots = &r.variants[i].slots;
            !self.options.flat_slots
                && conditions[i].as_ref().is_some_and(|c| !c.is_empty())
                && slots.iter().any(|s| !s.items.is_empty())
        };
        let flags: Vec<Option<String>> = (0..r.variants.len())
            .map(|i| flagged(i).then(|| names.flag(r, i)))
            .collect();

        self.body(&r.base, &root, r.at);
        if flags.iter().any(Option::is_some) {
            // Not inherited from a root further out.
            self.block(&root, Some(r.at), |w| {
                flags.iter().flatten().for_each(|f| w.flag(f, 0));
            });
        }
        self.slot = true;
        for s in &r.slots {
            self.body(&s.items, &names.slot(r, s), s.at);
        }
        self.slot = false;
        for ((v, condition), flag) in r.variants.iter().zip(&conditions).zip(&flags) {
            let Some(condition) = condition else { continue };
            let chosen = format!("{root}{condition}");
            self.body(&v.items, &chosen, v.at);
            if let Some(f) = flag {
                self.block(&chosen, Some(v.at), |w| w.flag(f, 1));
            }
            self.slot = true;
            for s in &v.slots {
                if self.options.flat_slots {
                    let selector = names.slot(r, s) + condition;
                    self.body(&s.items, &selector, s.at);
                    continue;
                }
                self.body(&s.items, &names.slot_when(r, s, condition), s.at);
                if let Some(f) = flag.as_ref().filter(|_| !s.items.is_empty()) {
                    self.deep = true;
                    self.block(&format!("@container style({f}: 1)"), Some(s.at), |w| {
                        w.body(&s.items, &names.slot(r, s), s.at);
                    });
                    self.deep = false;
                }
            }
            self.slot = false;
        }
    }

    /// Written by nobody, so there is no place in the source to name.
    fn flag(&mut self, name: &str, value: u8) {
        self.start_line();
        self.extra.insert(self.css.len());
        self.push(&format!("{name}: {value};\n"));
    }

    fn body(&mut self, items: &[Item], selector: &str, at: At) {
        let src = &self.sources[at.source].text;
        let mut i = 0;
        while i < items.len() {
            match &items[i] {
                Item::Declaration(_) => {
                    let run = items[i..]
                        .iter()
                        .take_while(|i| matches!(i, Item::Declaration(_)))
                        .count();
                    self.block(selector, Some(at), |w| {
                        for item in &items[i..i + run] {
                            if let Item::Declaration(d) = item {
                                let here = |span| At {
                                    source: at.source,
                                    span,
                                };
                                w.declaration(&d.name, here(d.value), d.important, here(d.span));
                            }
                        }
                    });
                    i += run;
                    continue;
                }
                Item::Style(r) => {
                    let nested = resolve(r.prelude.of(src), selector);
                    self.body(
                        &r.items,
                        &nested,
                        At {
                            source: at.source,
                            span: r.prelude,
                        },
                    );
                }
                Item::At(r) => {
                    let head = format!("@{} {}", r.name, r.prelude.of(src));
                    let here = At {
                        source: at.source,
                        span: r.name_span,
                    };
                    self.block(head.trim_end(), Some(here), |w| {
                        w.body(&r.items, selector, at)
                    });
                }
                Item::Invalid(_) => {}
            }
            i += 1;
        }
    }
}

/// Write a nested selector without nesting.
fn resolve(text: &str, parent: &str) -> String {
    // A compound that starts with a class or pseudo-class can be spliced in as
    // it is; anything else needs `:is()`, which is what native `&` means.
    let spliceable = parent.starts_with(['.', ':'])
        && parse_list(parent, None)
            .is_ok_and(|l| l.len() == 1 && l[0].rest.is_empty() && l[0].pseudo_element.is_none());
    let parent = if spliceable {
        parent.to_string()
    } else {
        format!(":is({parent})")
    };

    let tokens = lex(text).tokens;
    let mut depth = 0;
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            Kind::Open(_) | Kind::Function(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            Kind::Comma if depth == 0 => {
                pieces.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
    }
    pieces.push((start, tokens.len()));

    let one = |(a, b): (usize, usize)| {
        let toks = &tokens[a..b];
        let uses_parent = toks.iter().any(|t| t.kind == Kind::Delim('&'));
        let relative = toks
            .iter()
            .find(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
            .is_some_and(|t| matches!(t.kind, Kind::Delim('>' | '+' | '~')));
        let body: String = toks
            .iter()
            .map(|t| match t.kind {
                Kind::Delim('&') => parent.as_str(),
                Kind::Comment => "",
                Kind::Whitespace => " ",
                _ => Span::of(t.span, text),
            })
            .collect();
        let body = body.trim();
        if relative || !uses_parent {
            format!("{parent} {body}")
        } else {
            body.to_string()
        }
    };
    pieces.into_iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Source map v3 "mappings".
fn encode(marks: &[Mark]) -> String {
    let mut out = String::new();
    let (mut line, mut col, mut src, mut sl, mut sc) = (0, 0i64, 0i64, 0i64, 0i64);
    let mut first = true;
    for m in marks {
        while line < m.line {
            out.push(';');
            line += 1;
            col = 0;
            first = true;
        }
        if !first {
            out.push(',');
        }
        first = false;
        let now = [
            m.column as i64,
            m.source as i64,
            m.source_line as i64,
            m.source_column as i64,
        ];
        for (new, old) in now.into_iter().zip([&mut col, &mut src, &mut sl, &mut sc]) {
            vlq(new - *old, &mut out);
            *old = new;
        }
    }
    out
}

fn vlq(n: i64, out: &mut String) {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut n = if n < 0 { ((-n) << 1) | 1 } else { n << 1 } as usize;
    loop {
        let digit = n & 31;
        n >>= 5;
        out.push(CHARS[digit | if n > 0 { 32 } else { 0 }] as char);
        if n == 0 {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolving_nested_selectors() {
        for (text, parent, want) in [
            ("&:hover", ".b", ".b:hover"),
            ("svg", ".b", ".b svg"),
            ("> svg, & + &", ".b", ".b > svg, .b + .b"),
            (".dark &", ".b:where([x])", ".dark .b:where([x])"),
            (":not(&)", ".b", ":not(.b)"),
            ("& i", ".b:hover, .b:focus", ":is(.b:hover, .b:focus) i"),
            (".x&", "div.b", ".x:is(div.b)"),
            ("&:is(a, b)", ".b", ".b:is(a, b)"),
            ("&[title='&']", ".b", ".b[title='&']"),
        ] {
            assert_eq!(resolve(text, parent), want);
        }
    }

    #[test]
    fn vlq_digits() {
        let e = |n| {
            let mut s = String::new();
            vlq(n, &mut s);
            s
        };
        assert_eq!(
            [e(0), e(1), e(-1), e(16), e(-1000)],
            ["A", "C", "D", "gB", "x+B"]
        );
    }
}
