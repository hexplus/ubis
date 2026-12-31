//! Do two stylesheets give every element the same styles?
//!
//! Both are taken apart into declarations, each with one selector, its
//! conditions and its layer. They mean the same if both have the same ones,
//! and whatever two of them have changed places can never decide by their
//! order. `docs/verifying.md` has the argument. A difference that is found may
//! still not matter; nothing is said to be the same without proof.

use crate::imports::{Import, Linked};
use crate::ir::{Ir, NOT_LOADED, Unmodeled, build_imported, differs};
use crate::matching::valid;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use ubis_cascade::Tri;
use ubis_cascade::condition::compatible;
use ubis_cascade::precedence::{Criterion, compare};
use ubis_cascade::property::overlap;
use ubis_cascade::selector::intersect;
use ubis_syntax::{Item, Kind, Sheet, Span, lex, normalize};

/// Pairs that are looked at before giving up.
const MAX_PAIRS: usize = 3_000_000;
/// Declarations, each counted once for every selector of its list.
const MAX_PARTS: usize = 400_000;
/// Differences in order that are listed.
const MAX_LISTED: usize = 50;

/// A place in one of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub source: usize,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Difference {
    /// Only in the first.
    Gone { at: At, what: String },
    /// Only in the second.
    New { at: At, what: String },
    /// These can be on one element, and the later one wins, which is another
    /// one in the second. The places are of the second.
    Order {
        first: (At, String),
        second: (At, String),
        /// The two certainly meet on some element.
        certain: bool,
    },
    /// Layers are named in another order.
    Layers { old: String, new: String },
}

/// One declaration for one selector.
struct Part {
    decl: usize,
    /// Which selectors of its rule. All of them if they stand or fall together.
    selectors: Vec<usize>,
    at: At,
}

/// A stylesheet, taken apart.
struct Parts {
    ir: Ir,
    /// By everything that matters about a part; the last one of equals.
    by_key: HashMap<String, usize>,
    parts: Vec<Part>,
    /// At-rules that say something by themselves, by kind and name.
    rules: BTreeMap<String, Vec<(String, At)>>,
}

/// At-rules for which it does not matter where among the styles they are.
const APART: [&str; 14] = [
    "keyframes",
    "-webkit-keyframes",
    "-moz-keyframes",
    "font-face",
    "property",
    "counter-style",
    "charset",
    "namespace",
    "page",
    "font-feature-values",
    "font-palette-values",
    "view-transition",
    "position-try",
    "color-profile",
];

/// Nothing if they are the same. The error says why that cannot be decided.
pub fn differences(old: &Linked, new: &Linked) -> Result<Vec<Difference>, String> {
    for (which, linked) in [("first", old), ("second", new)] {
        let whole = |s: &Sheet| s.unclosed.is_empty() && s.too_deep.is_empty();
        if let Some(i) = linked.sheets.iter().position(|s| !whole(s)) {
            return Err(format!(
                "{}: something in the {which} stylesheet is never closed",
                linked.sources[i].path
            ));
        }
    }
    // It goes back to the rule before, so it matters which declarations are
    // together in one.
    let texts =
        |l: &Linked| -> Vec<String> { l.sources.iter().map(|s| normalize(&s.text)).collect() };
    if old.sheets.iter().chain(&new.sheets).any(reverts) {
        return match texts(old) == texts(new) && old.links == new.links {
            true => Ok(Vec::new()),
            false => Err("`revert-rule` is used, which depends on how rules are divided".into()),
        };
    }
    let mut all = old.sheets.iter().chain(&new.sheets);
    if texts(old) != texts(new) && all.any(|s| differs(&s.items, s, false)) {
        let why = "declarations in a group in `@scope`, or something broken there, are read differently by browsers";
        return Err(why.into());
    }
    let (a, b) = (Parts::new(old)?, Parts::new(new)?);
    let mut out = Vec::new();
    let only = |x: &Parts, y: &Parts| {
        let mut l: Vec<usize> = x
            .by_key
            .iter()
            .filter(|(k, _)| !y.by_key.contains_key(*k))
            .map(|(_, i)| *i)
            .collect();
        l.sort_unstable();
        // A declaration with several selectors is one thing to look at.
        l.dedup_by_key(|i| x.parts[*i].decl);
        l
    };
    for i in only(&a, &b) {
        let (at, what) = a.shown(i);
        out.push(Difference::Gone { at, what });
    }
    for i in only(&b, &a) {
        let (at, what) = b.shown(i);
        out.push(Difference::New { at, what });
    }
    rules(&a, &b, &mut out);
    let (x, y) = (mentions(&a.ir), mentions(&b.ir));
    if x != y {
        let show = |l: Vec<(&str, &str)>| {
            let l: Vec<&str> = l.into_iter().map(|m| m.0).collect();
            l.join(", ")
        };
        out.push(Difference::Layers {
            old: show(x),
            new: show(y),
        });
    }
    order(&a, &b, &mut out)?;
    Ok(out)
}

/// Can a value be `revert-rule`? With `attr(x type(*))` it can come from the
/// markup.
fn reverts(sheet: &Sheet) -> bool {
    let has = |f: &dyn Fn(&Kind) -> bool| sheet.tokens.iter().any(|t| f(&t.kind));
    let calls = |k: &Kind, n: &str| matches!(k, Kind::Function(f) if f.eq_ignore_ascii_case(n));
    has(&|k| matches!(k, Kind::Ident(i) if i.eq_ignore_ascii_case("revert-rule")))
        || has(&|k| calls(k, "attr")) && has(&|k| calls(k, "type"))
}

/// The mentions of layers that can decide on their order.
fn mentions(ir: &Ir) -> Vec<(&str, &str)> {
    once(&ir.layers)
}

fn once(layers: &[(String, String)]) -> Vec<(&str, &str)> {
    let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
    let all = layers.iter().map(|(n, c)| (n.as_str(), c.as_str()));
    // After one without conditions, others change nothing.
    all.filter(|(n, c)| !seen.contains(&(*n, "")) && seen.insert((n, c)))
        .collect()
}

fn rules(a: &Parts, b: &Parts, out: &mut Vec<Difference>) {
    let none = Vec::new();
    let kinds: BTreeSet<&String> = a.rules.keys().chain(b.rules.keys()).collect();
    for k in kinds {
        let (x, y) = (
            a.rules.get(k).unwrap_or(&none),
            b.rules.get(k).unwrap_or(&none),
        );
        let same = x.iter().map(|r| &r.0).eq(y.iter().map(|r| &r.0));
        if same {
            continue;
        }
        let before = out.len();
        let texts =
            |l: &[(String, At)]| -> BTreeSet<String> { l.iter().map(|r| r.0.clone()).collect() };
        let (in_x, in_y) = (texts(x), texts(y));
        for (text, at) in x.iter().filter(|r| !in_y.contains(&r.0)) {
            out.push(Difference::Gone {
                at: *at,
                what: short(text),
            });
        }
        for (text, at) in y.iter().filter(|r| !in_x.contains(&r.0)) {
            out.push(Difference::New {
                at: *at,
                what: short(text),
            });
        }
        // The same ones, in another order or number.
        if let (true, Some((text, at))) = (out.len() == before, y.first().or(x.first())) {
            let what = format!("{}, repeated or in another order", short(text));
            out.push(Difference::New { at: *at, what });
        }
    }
}

/// Pairs that changed places, and can decide by that.
fn order(a: &Parts, b: &Parts, out: &mut Vec<Difference>) -> Result<(), String> {
    // Place in the first, place in the second, by property.
    let mut names: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
    let mut both: Vec<(usize, usize)> = Vec::new();
    for (k, i) in &a.by_key {
        if let Some(j) = b.by_key.get(k) {
            both.push((*i, *j));
        }
    }
    both.sort_unstable();
    // Whatever has everything before and after it where it was, is no part of
    // such a pair.
    let mut least = vec![usize::MAX; both.len() + 1];
    for (n, (_, j)) in both.iter().enumerate().rev() {
        least[n] = least[n + 1].min(*j);
    }
    let mut most = None;
    let mut n = 0;
    both.retain(|(_, j)| {
        n += 1;
        let clean = most.is_none_or(|m| m < *j) && *j < least[n];
        most = most.max(Some(*j));
        !clean
    });
    for &(i, j) in &both {
        let name = a.ir.decls[a.parts[i].decl].name.as_str();
        names.entry(name).or_default().push((i, j));
    }
    let mut left = MAX_PAIRS;
    let mut listed = 0;
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let list: Vec<(&str, Vec<(usize, usize)>)> = names.into_iter().collect();
    for (n, (p, x)) in list.iter().enumerate() {
        for (q, y) in &list[n..] {
            left = left
                .checked_sub(1)
                .ok_or("there are too many rules in another order to compare them")?;
            if overlap(p, q) == Tri::No {
                continue;
            }
            for &(i, j) in x {
                // Those of the other property on the other side of it.
                let from = y.partition_point(|(k, _)| *k <= i);
                let sides = [(&y[..from], true), (&y[from..], false)];
                for (part, before) in sides {
                    // The same property is on both sides of the loop.
                    if p == q && before {
                        continue;
                    }
                    left = left
                        .checked_sub(part.len())
                        .ok_or("there are too many rules in another order to compare them")?;
                    for &(k, l) in part.iter().filter(|(k, l)| *k != i && (*l < j) != before) {
                        let Some(certain) = a.decides(i, k) else {
                            continue;
                        };
                        let (d, e) = (b.parts[j].decl, b.parts[l].decl);
                        if !seen.insert((d.min(e), d.max(e))) {
                            continue;
                        }
                        listed += 1;
                        if listed > MAX_LISTED {
                            return Ok(());
                        }
                        let (first, second) = if j < l { (j, l) } else { (l, j) };
                        out.push(Difference::Order {
                            first: b.shown(first),
                            second: b.shown(second),
                            certain,
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

impl Parts {
    fn new(linked: &Linked) -> Result<Parts, String> {
        let ir = build_imported(linked);
        let mut out = Parts {
            by_key: HashMap::new(),
            parts: Vec::new(),
            rules: BTreeMap::new(),
            ir,
        };
        let ir = &out.ir;
        let missing = |u: &&Unmodeled| u.reason == NOT_LOADED;
        let mut missing = ir.unmodeled.iter().filter(missing);
        if missing.any(|u| linked.links.contains_key(&(u.source, u.span.start))) {
            return Err("files are imported too often to compare them".into());
        }
        let spaces: Vec<String> = (0..linked.sheets.len())
            .map(|i| spaces(linked, i))
            .collect();
        // What each rule adds to the keys of its declarations.
        let mut heads: Vec<Vec<(String, Vec<usize>)>> = Vec::with_capacity(ir.rules.len());
        for (i, r) in ir.rules.iter().enumerate() {
            let conditions: Vec<String> =
                r.conditions.iter().map(|c| tight(&c.text, false)).collect();
            let around = format!(
                "{}\n{:?}\n{:?}\n{}\n{}",
                conditions.join("\n"),
                ir.layer_of[i],
                r.namespace,
                cased(&r.text),
                if r.text.contains('|') {
                    &spaces[r.source]
                } else {
                    ""
                },
            );
            let whole = || vec![(format!("{around}?{}", r.text), Vec::new())];
            heads.push(match &r.selectors {
                None => whole(),
                Some(l) => {
                    let texts: Vec<String> = l.iter().map(|s| format!("{s:?}")).collect();
                    // What the rule around it is, is not in these.
                    let open = |t: &String| t.contains('&') || t.contains("text: \"?\"");
                    if r.text.contains(" / ") && texts.iter().any(open) {
                        let all = (0..l.len()).collect();
                        vec![(format!("{around}?{}", r.text), all)]
                    } else if l.len() == 1 || l.iter().all(valid) {
                        let one = |(k, t): (usize, &String)| (format!("{around}{t}"), vec![k]);
                        texts.iter().enumerate().map(one).collect()
                    } else {
                        // One that a browser does not know takes the others
                        // along.
                        let mut texts = texts;
                        texts.sort();
                        let all = (0..l.len()).collect();
                        vec![(format!("{around}{}", texts.join(",")), all)]
                    }
                }
            });
        }
        for (i, d) in ir.decls.iter().enumerate() {
            let r = ir.rule_of(d);
            if r.invalid {
                continue;
            }
            if out.parts.len() > MAX_PARTS {
                return Err("the stylesheet is too large to compare".into());
            }
            // Scripts and style queries can see how a custom property is written.
            let value = match d.name.starts_with("--") {
                true => d.value.clone(),
                false => tight(&d.value, true),
            };
            for (head, selectors) in &heads[d.rule] {
                let key = format!("{head}\n{}:{value}!{}", d.name, d.important);
                // Of two equal ones the first never wins.
                out.by_key.insert(key, out.parts.len());
                out.parts.push(Part {
                    decl: i,
                    selectors: selectors.clone(),
                    at: At {
                        source: r.source,
                        span: d.span,
                    },
                });
            }
        }
        let mut marks: HashMap<(usize, usize), VecDeque<(usize, usize)>> = HashMap::new();
        for (u, before) in ir.unmodeled.iter().zip(&ir.before) {
            let place = (u.source, u.span.start);
            marks.entry(place).or_default().push_back(*before);
        }
        let mut walk = Walk {
            linked,
            marks,
            stack: Vec::new(),
            after: String::new(),
            rules: BTreeMap::new(),
            lost: false,
        };
        for root in &linked.roots {
            walk.file(*root, "");
        }
        if walk.lost {
            return Err("the place of an at-rule is not known".into());
        }
        // What comes before those at-rules for which that matters.
        let mut last: Vec<(usize, &str)> = Vec::new();
        for (k, i) in &out.by_key {
            last.push((out.parts[*i].decl, k));
        }
        last.sort_unstable();
        let mut known: HashMap<(usize, usize), u64> = HashMap::new();
        for (kind, list) in walk.rules {
            let list = list.into_iter().map(|(mut text, at, order)| {
                if let Some((decls, layers)) = order {
                    let n = last.partition_point(|(d, _)| *d < decls);
                    let hash = known.entry((n, layers)).or_insert_with(|| {
                        let mut before: Vec<&str> = last[..n].iter().map(|l| l.1).collect();
                        before.sort_unstable();
                        let named = once(&out.ir.layers[..layers]);
                        for (name, around) in named {
                            before.extend([name, around]);
                        }
                        hash(&before)
                    });
                    text += &format!("\n{hash:x}");
                }
                (text, at)
            });
            out.rules.insert(kind, list.collect());
        }
        Ok(out)
    }

    /// Can the order of these two decide what an element gets? And do they
    /// certainly meet?
    fn decides(&self, i: usize, k: usize) -> Option<bool> {
        let (x, y) = (&self.parts[i], &self.parts[k]);
        let (d, e) = (&self.ir.decls[x.decl], &self.ir.decls[y.decl]);
        // The same value, whoever wins.
        if d.name == e.name && d.value == e.value && d.important == e.important {
            return None;
        }
        let (r, s) = (self.ir.rule_of(d), self.ir.rule_of(e));
        let meet = compatible(&r.conditions, &s.conditions);
        if meet == Tri::No {
            return None;
        }
        let (Some(p), Some(q)) = (&r.selectors, &s.selectors) else {
            return Some(false);
        };
        let mut out = None;
        for a in x.selectors.iter().map(|n| &p[*n]) {
            for b in y.selectors.iter().map(|n| &q[*n]) {
                let by_order = compare(&self.ir.precedence(d, a), &self.ir.precedence(e, b))
                    .is_none_or(|(_, c)| c == Criterion::Order);
                if !by_order {
                    continue;
                }
                let hit = intersect(a, b).result;
                if hit != Tri::No {
                    let sure = hit.and(meet).and(overlap(&d.name, &e.name)) == Tri::Yes;
                    out = Some(out == Some(true) || sure);
                }
            }
        }
        out
    }

    fn shown(&self, part: usize) -> (At, String) {
        let p = &self.parts[part];
        let d = &self.ir.decls[p.decl];
        let r = self.ir.rule_of(d);
        let conditions = r.conditions.iter().map(|c| format!("{} ", c.text));
        let important = if d.important { " !important" } else { "" };
        let text = format!(
            "{}{} {{ {}: {}{important} }}",
            conditions.collect::<String>(),
            r.text,
            d.name,
            d.value
        );
        (p.at, short(&text))
    }
}

fn hash(list: &[&str]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    list.hash(&mut h);
    h.finish()
}

fn short(text: &str) -> String {
    const LENGTH: usize = 120;
    let line = text.lines().next().unwrap_or("");
    match line.char_indices().nth(LENGTH) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line.to_string(),
    }
}

/// The namespaces that a file names.
fn spaces(linked: &Linked, source: usize) -> String {
    let src = &linked.sources[source].text;
    let mut out = String::new();
    for item in &linked.sheets[source].items {
        if let Item::At(r) = item
            && r.name == "namespace"
        {
            out += &normalize(r.prelude.of(src));
            out.push(';');
        }
    }
    out
}

/// Names with capitals that are not classes. In SVG they are other names, and
/// the model does not keep them.
fn cased(selector: &str) -> String {
    if !selector.contains(|c: char| c.is_ascii_uppercase()) {
        return String::new();
    }
    let tokens = lex(selector).tokens;
    let mut names = BTreeSet::new();
    for (i, t) in tokens.iter().enumerate() {
        let class = i > 0 && tokens[i - 1].span.of(selector) == ".";
        if let Kind::Ident(n) = &t.kind
            && !class
            && n.contains(|c: char| c.is_ascii_uppercase())
        {
            names.insert(n.as_str());
        }
    }
    names.into_iter().collect::<Vec<_>>().join(" ")
}

/// The text without what makes no difference: most white space, how strings are
/// quoted, and zeros that numbers do not need. `values`: there are no selectors
/// in it, so that `#FFF` is a color.
fn tight(text: &str, values: bool) -> String {
    let all = lex(text).tokens;
    let mut out = String::with_capacity(text.len());
    let mut last: Option<&Kind> = None;
    let mut gap = false;
    let relation = |k: &Kind| matches!(k, Kind::Delim('<' | '>' | '='));
    for (i, t) in all.iter().enumerate() {
        match &t.kind {
            Kind::Whitespace => {
                gap = true;
                continue;
            }
            Kind::Comment => {
                if !gap && last.is_some() {
                    out.push_str("/**/");
                }
                continue;
            }
            // A custom property keeps its white space.
            Kind::Ident(n) if n.starts_with("--") => {
                let blank = |k: &Kind| matches!(k, Kind::Whitespace | Kind::Comment);
                let next = all[i + 1..].iter().find(|t| !blank(&t.kind));
                if next.is_some_and(|t| t.kind == Kind::Colon) {
                    return normalize(text);
                }
            }
            _ => {}
        }
        let separate = |k: &Kind| {
            matches!(
                k,
                Kind::Comma
                    | Kind::Semicolon
                    | Kind::Open('{')
                    | Kind::Close('}')
                    | Kind::Delim('/')
            )
        };
        let needed = last.is_some_and(|l| {
            !separate(l)
                && !separate(&t.kind)
                && !matches!(l, Kind::Open(_) | Kind::Function(_) | Kind::Colon)
                && !matches!(t.kind, Kind::Close(_))
                && relation(l) == relation(&t.kind)
        });
        if gap && needed {
            out.push(' ');
        }
        gap = false;
        if t.kind == Kind::Close('}') && out.ends_with(';') {
            out.pop();
        }
        let written = t.span.of(text);
        match &t.kind {
            Kind::String(s) => out.push_str(&format!("{s:?}")),
            Kind::Number(_) | Kind::Percentage | Kind::Dimension(..) => {
                out.push_str(&number(written));
            }
            Kind::Hash(h, _) if values && h.bytes().all(|b| b.is_ascii_hexdigit()) => {
                out.push('#');
                out.push_str(&h.to_ascii_lowercase());
            }
            _ => out.push_str(written),
        }
        last = Some(&t.kind);
    }
    out
}

/// `0.50px` is `.5px`. But `1.0` is not `1`, which can be where `1.0` cannot.
fn number(text: &str) -> String {
    let Some((whole, rest)) = text.split_once('.') else {
        return text.to_string();
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (part, unit) = rest.split_at(digits);
    let short = part.trim_end_matches('0');
    let part = if short.is_empty() { part } else { short };
    let whole = match whole {
        "0" => "",
        "-0" => "-",
        "+0" => "+",
        _ => whole,
    };
    format!("{whole}.{part}{unit}")
}

/// What animation `@keyframes` names, however it is written.
fn animation(prelude: &str) -> String {
    let tokens = lex(prelude).tokens;
    let name = tokens.iter().find_map(|t| match &t.kind {
        Kind::Ident(n) | Kind::String(n) => Some(n.clone()),
        _ => None,
    });
    format!("keyframes {}", name.unwrap_or_default())
}

/// Finds everything that is not a declaration.
struct Walk<'a> {
    linked: &'a Linked,
    /// How many declarations and mentions of layers come before an at-rule, for
    /// each time that its file is imported.
    marks: HashMap<(usize, usize), VecDeque<(usize, usize)>>,
    stack: Vec<usize>,
    /// What is before an at-rule that only counts at the start of a file.
    after: String,
    /// The text, and what comes before it, if that matters.
    #[allow(clippy::type_complexity)]
    rules: BTreeMap<String, Vec<(String, At, Option<(usize, usize)>)>>,
    lost: bool,
}

impl Walk<'_> {
    fn file(&mut self, source: usize, around: &str) {
        self.stack.push(source);
        let linked = self.linked;
        let src = &linked.sources[source].text;
        // Whether these count depends on what is before them.
        let mut before = String::new();
        for item in &linked.sheets[source].items {
            let span = item.span();
            let text = normalize(span.of(src));
            let (name, block) = match item {
                Item::At(r) => (r.name.as_str(), r.body.is_some()),
                _ => ("", false),
            };
            let early = matches!(name, "import" | "namespace" | "charset") && !block;
            let first = if name == "charset" {
                span.start == 0
            } else {
                before.is_empty()
            };
            self.after = match early && !first {
                true => format!("\nafter {:x}", hash(&[&before])),
                false => String::new(),
            };
            let link = linked.links.get(&(source, span.start));
            match (item, link) {
                (Item::At(r), Some(to)) if name == "import" => {
                    if !first {
                        self.add(source, "import", format!("{around}{text}"), span, false);
                    }
                    if self.stack.contains(to) {
                        self.add(source, "import", format!("{around}{text}"), span, false);
                        continue;
                    }
                    let import = Import::read(r.prelude.of(src));
                    let outer = import.map_or(String::new(), |i| i.around());
                    self.file(*to, &format!("{around}{outer}"));
                }
                _ => self.items(source, std::slice::from_ref(item), around, false),
            }
            if !matches!(name, "import" | "charset") && !text.trim_matches(';').is_empty() {
                before += &text;
                before.push('\n');
            }
        }
        self.stack.pop();
    }

    /// `styled`: a selector says what declarations in here are for.
    fn items(&mut self, source: usize, items: &[Item], around: &str, styled: bool) {
        let src = &self.linked.sources[source].text;
        for item in items {
            match item {
                Item::Declaration(_) => {}
                Item::Style(r) => {
                    let head = normalize(r.prelude.of(src));
                    // An element can have a `::before` without any styles.
                    if r.items.is_empty() && head.contains(':') {
                        let text = format!("{around}{head} {{}}");
                        self.add(source, "empty", text, r.span, false);
                    }
                    self.items(source, &r.items, &format!("{around}{head} {{ "), true);
                }
                Item::At(r) => {
                    let head = format!("@{} {}", r.name, tight(r.prelude.of(src), false));
                    let inner = format!("{around}{head} {{ ");
                    match (r.name.as_str(), r.body.is_some()) {
                        ("media" | "supports" | "container" | "layer", true) => {
                            self.items(source, &r.items, &inner, styled);
                        }
                        // In a rule, `&` is another one for each.
                        ("scope", true) if !styled => {
                            self.items(source, &r.items, &inner, false);
                        }
                        ("layer", false) => {}
                        (name, _) => {
                            let apart = APART.contains(&name);
                            let text = format!("{around}{}", tight(r.span.of(src), apart));
                            let kind = match name {
                                _ if name.ends_with("keyframes") => &animation(r.prelude.of(src)),
                                _ if apart => name,
                                _ => "other",
                            };
                            self.add(source, kind, text, r.span, !apart);
                        }
                    }
                }
                Item::Invalid(other) => {
                    let text = normalize(other.span.of(src));
                    if !text.trim_matches(';').trim().is_empty() {
                        let text = format!("{around}{text}");
                        self.add(source, "alone", text, other.span, false);
                    }
                }
            }
        }
    }

    fn add(&mut self, source: usize, kind: &str, mut text: String, span: Span, ordered: bool) {
        let mark = match ordered {
            true => {
                let list = self.marks.get_mut(&(source, span.start));
                // `@scope` is marked at its name.
                let mark = list.and_then(VecDeque::pop_front);
                self.lost |= mark.is_none();
                mark
            }
            false => None,
        };
        text += &self.after;
        let list = self.rules.entry(kind.to_string()).or_default();
        list.push((text, At { source, span }, mark));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;
    use crate::imports::link;

    fn found(old: &str, new: &str) -> Vec<Difference> {
        answer(old, new).unwrap()
    }

    fn answer(old: &str, new: &str) -> Result<Vec<Difference>, String> {
        let one = |text: &str| {
            let source = Source {
                path: "x.css".into(),
                text: text.into(),
            };
            link(vec![source], &|_, _| None)
        };
        differences(&one(old), &one(new))
    }

    #[test]
    fn the_same_styles() {
        for (old, new) in [
            ("", "/* nothing */ ;"),
            (".a{top:0}.b{left:0}", ".b { left: 0 }\n.a { top: 0; }"),
            (".a,.b{top:0}", ".b{top:0}.a{top:0}"),
            (".a{top:0;top:1px;top:0}", ".a{top:1px;top:0}"),
            (
                "@scope (.p){color:red;.c{top:0}}",
                "@scope (.p){.c{top:0}color:red}",
            ),
            // Never on one element.
            (
                ".a::before{top:0}.a{top:1px}",
                ".a{top:1px}.a::before{top:0}",
            ),
            (
                "@media (width<9px){.a{top:0}}@media (width>9px){.b{top:1px}}",
                "@media (width>9px){.b{top:1px}}@media (width<9px){.a{top:0}}",
            ),
            // Something else decides.
            (".a.b{top:0}.a{top:1px}", ".a{top:1px}.a.b{top:0}"),
            (
                ".a{top:0!important}.b{top:1px}",
                ".b{top:1px}.a{top:0!important}",
            ),
            (
                "@layer x{.a{top:0}}.b{top:1px}",
                "@layer x;.b{top:1px}@layer x{.a{top:0}}",
            ),
            // Whoever wins, it is the same.
            (".a{top:0}.b{top:0}", ".b{top:0}.a{top:0}"),
            (
                "@keyframes a{}@keyframes b{}",
                "@keyframes b{}@keyframes a{}",
            ),
            (".a{&.b{top:0}left:0}", ".a{left:0}.a{&.b{top:0}}"),
            (".x{colr{top:0}}", ".x{colr{top:0}}"),
            // Only written differently.
            (
                "@media ( min-width:0.50em ) and (width>=1px){.a>.b{color:RGB(0 0 0/.5);margin:-0.5px;content:'a'}}",
                "@media (min-width: .5em) and (width >= 1px) { .a > .b { color: RGB( 0 0 0 / 0.5 ); margin: -.50px; content: \"a\"; } }",
            ),
            (
                "@keyframes k{from,to{color:#FFF;top:0}}",
                "@keyframes k { from , to { color: #fff; top: 0; } }",
            ),
        ] {
            assert!(found(old, new).is_empty(), "{old} {:?}", found(old, new));
        }
    }

    #[test]
    fn what_is_not_decided() {
        for (old, new) in [
            (".a{top:0;top:revert-rule}", ".a{top:0}.a{top:revert-rule}"),
            (".a{top:0;top:var(--x,revert\\-RULE)}", ".a{top:0}"),
            (".a{top:0", ".a{top:0}"),
            ("a{".repeat(2000).as_str(), ""),
        ] {
            assert!(answer(old, new).is_err(), "{old}");
        }
        assert!(found(".a{top:revert-rule}", ".a{top:revert-rule}\n").is_empty());
    }

    #[test]
    fn other_styles() {
        for (old, new, count) in [
            (".a{top:0}", ".a{top:1px}", 2),
            (".a{top:0}.b{top:1px}", ".b{top:1px}.a{top:0}", 1),
            (".a{top:0}.b{inset:1px}", ".b{inset:1px}.a{top:0}", 1),
            // Unknown properties, and unknown selectors.
            (".a{foo:0}.b{bar:1px}", ".b{bar:1px}.a{foo:0}", 1),
            (".a{top:0}:new(x){top:1px}", ":new(x){top:1px}.a{top:0}", 1),
            (".a,:new{top:0}", ".a{top:0}:new{top:0}", 3),
            (
                "@layer x{}@layer y{.a{top:0}}",
                "@layer y{.a{top:0}}@layer x{}",
                1,
            ),
            (
                "@media x{@layer a;}@layer b,a;",
                "@layer b,a;@media x{@layer a;}",
                1,
            ),
            (
                "@font-face{a:b}@font-face{c:d}",
                "@font-face{c:d}@font-face{a:b}",
                1,
            ),
            (
                "@keyframes a{}@keyframes a{to{top:0}}",
                "@keyframes a{to{top:0}}@keyframes a{}",
                1,
            ),
            ("@new{.a{top:0}}.b{top:0}", ".b{top:0}@new{.a{top:0}}", 2),
            ("@import 'a';", "", 1),
            (".a::before{}", "", 1),
            (".a{top:0;;foo bar}", ".a{top:0}", 1),
            // An import that comes too late, and what it may bring.
            (".a{top:0}@import 'a';", "@import 'a';.a{top:0}", 2),
            ("@import 'a';@import 'b';", "@import 'b';@import 'a';", 1),
            ("@namespace 'x';.a{top:0}", ".a{top:0}@namespace 'x';", 4),
            ("@scope(.a){top:0}", "@scope(.a){top:1px}", 2),
            (".a{@scope(&){b{top:0}}}", ".c{@scope(&){b{top:0}}}", 2),
            (".a:new(x){&.b{top:0}}", ".a:new(y){&.b{top:0}}", 2),
            ("linearGradient{top:0}", "lineargradient{top:0}", 2),
            (
                "@keyframes a{}@-webkit-keyframes 'a'{}",
                "@-webkit-keyframes 'a'{}@keyframes a{}",
                1,
            ),
            ("@new{@layer a;}@layer b;", "@layer b;@new{@layer a;}", 2),
            (".a{--x:a/**/b}", ".a{--x:ab}", 2),
            (".a{--x:a,b}", ".a{--x:a, b}", 2),
            (".a{z-index:1.0}", ".a{z-index:1}", 2),
            (".a{margin:1px -1px}", ".a{margin:1px - 1px}", 2),
            (".a{top:calc(1px + 1px)}", ".a{top:calc(1px +1px)}", 2),
            (
                "@media (width > =1px){.a{top:0}}",
                "@media (width >=1px){.a{top:0}}",
                2,
            ),
            ("@media not (a){.a{top:0}}", "@media not(a){.a{top:0}}", 2),
            ("@new{#FAB{top:0}}", "@new{#fab{top:0}}", 2),
            // Browsers count `&` differently here.
            (
                "p{top:0}p,.q::before{&{top:1px}}",
                "p,.q::before{&{top:1px}}p{top:0}",
                1,
            ),
            (".a{content:'a  b'}", ".a{content:'a b'}", 2),
        ] {
            assert_eq!(found(old, new).len(), count, "{old} {:?}", found(old, new));
            assert!(!found(new, old).is_empty(), "{new}");
        }
    }
}
