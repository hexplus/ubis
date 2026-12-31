//! What a name, a rule, a file or a change reaches: the rules that depend on
//! it, by way of custom properties, animations and `@apply`, and the places in
//! markup that these rules are for.
//!
//! Too much is better here than too little. What cannot be followed is said.

use crate::index::{Form, Index, Place, Space, Symbol};
use crate::site::only;
use crate::verify::{Answer, Verified};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use ubis_analysis::Source;
use ubis_analysis::same::{At, Difference};
use ubis_analysis::value::inherits;
use ubis_cascade::Tri;
use ubis_cascade::selector::{Combinator, Complex, Simple};
use ubis_markup::{embedded, script, tags};
use ubis_syntax::selector::{parse_list, parse_scoped};
use ubis_syntax::{Item, Kind, Span, lex, normalize, parse};

/// Where to begin.
pub enum Start {
    Name(Symbol),
    /// All styles of a file.
    File(usize),
    /// What is at this place in a file.
    Place(usize, usize),
}

/// A rule that is reached.
#[derive(Debug)]
pub struct Rule {
    pub at: Spot,
    /// With what is around it: `@media print / .a`
    pub head: String,
    /// The declarations that matter, or none if all of them do.
    pub declarations: Vec<String>,
    /// The names that lead here.
    pub through: Vec<String>,
}

/// A place, in the files as they are or as they were.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Spot {
    pub old: bool,
    pub source: usize,
    pub start: usize,
}

/// Elements that the rules are for, by a name that they have.
#[derive(Debug)]
pub struct Elements {
    /// `.btn` or `<p>`
    pub name: String,
    /// The file that the name is of, if it is not everybody's.
    pub of: Option<String>,
    /// These themselves.
    pub on: bool,
    /// What is inside them, by a selector or because it inherits.
    pub inside: bool,
    /// What comes after them.
    pub after: bool,
    /// In markup and scripts. Those with a doubt are last.
    pub places: Vec<Place>,
}

#[derive(Debug, Default)]
pub struct Impact {
    /// Where a custom property or an animation gets its value.
    pub given: Vec<Place>,
    pub rules: Vec<Rule>,
    pub elements: Vec<Elements>,
    /// Where markup and scripts use a custom property that is reached.
    pub uses: Vec<(String, Place)>,
    /// What is not known, and what reaches further than any list.
    pub open: Vec<String>,
    /// The files as they were, for places that are old.
    pub before: Vec<Source>,
}

/// Names of which also doubtful places are looked for. This takes time for
/// each of them.
const MAX_SEARCHED: usize = 200;

/// A rule or an at-rule with a block.
struct Block {
    source: usize,
    span: Span,
    /// Where the block starts. Before that is what it is about.
    body: usize,
    parent: Option<usize>,
    /// `.a`, or `@media print`
    head: String,
    what: What,
    declarations: Vec<Declared>,
}

enum What {
    /// `None`: a selector that is not understood.
    Rule(Option<Vec<Complex>>),
    /// The `style` attribute of an element.
    Inline,
    Frames(String),
    /// Of Tailwind: a class that is made here.
    Utility(String),
    Group,
    Other,
}

struct Declared {
    name: String,
    span: Span,
    text: String,
}

/// The styles of some files, by place.
#[derive(Default)]
struct Styles {
    blocks: Vec<Block>,
    /// Blocks of each file, in the order in which they start.
    of: HashMap<usize, Vec<usize>>,
    children: HashMap<usize, Vec<usize>>,
}

impl Styles {
    fn read(&mut self, source: usize, file: &Source) {
        if file.path.ends_with(".css") {
            self.sheet(source, &file.text);
        } else if !script(file) {
            let e = embedded(&file.text);
            for s in &e.sheets {
                self.sheet(source, &only(&file.text, &[*s], ""));
            }
            if !e.inline.is_empty() {
                self.sheet(source, &only(&file.text, &e.inline, "*{}"));
                let list = self.of.get(&source).into_iter().flatten();
                let inline: Vec<usize> = list
                    .copied()
                    .filter(|b| {
                        let at = self.blocks[*b].body;
                        e.inline.iter().any(|s| s.start == at)
                    })
                    .collect();
                for b in inline {
                    self.blocks[b].what = What::Inline;
                    self.blocks[b].head = "style".into();
                }
            }
        }
        if let Some(l) = self.of.get_mut(&source) {
            l.sort_by_key(|b| self.blocks[*b].span.start);
        }
    }

    fn sheet(&mut self, source: usize, text: &str) {
        self.items(source, text, &parse(text).items, None, None, false);
    }

    fn items(
        &mut self,
        source: usize,
        src: &str,
        items: &[Item],
        inside: Option<usize>,
        parent: Option<&[Complex]>,
        scoped: bool,
    ) {
        for item in items {
            let (span, body, head, what, inner) = match item {
                Item::Declaration(d) => {
                    if let Some(b) = inside {
                        self.blocks[b].declarations.push(Declared {
                            name: d.name.clone(),
                            span: d.span,
                            text: normalize(d.span.of(src).trim_end_matches(';')),
                        });
                    }
                    continue;
                }
                Item::Style(r) => {
                    let text = r.prelude.of(src);
                    let list = match scoped {
                        true => parse_scoped(text),
                        false => parse_list(text, parent),
                    };
                    let what = What::Rule(list.ok());
                    (r.span, r.body.start, normalize(text), what, &r.items)
                }
                Item::At(r) => {
                    let Some(body) = r.body else { continue };
                    let word = || {
                        let tokens = lex(r.prelude.of(src)).tokens;
                        tokens.into_iter().find_map(|t| match t.kind {
                            Kind::Ident(n) | Kind::String(n) => Some(n),
                            _ => None,
                        })
                    };
                    let what = match r.name.as_str() {
                        n if n.ends_with("keyframes") => What::Frames(word().unwrap_or_default()),
                        "utility" => What::Utility(word().unwrap_or_default()),
                        "media" | "supports" | "container" | "layer" | "scope"
                        | "starting-style" | "variant" => What::Group,
                        _ => What::Other,
                    };
                    let head = normalize(&format!("@{} {}", r.name, r.prelude.of(src)));
                    (r.span, body.start, head, what, &r.items)
                }
                Item::Invalid(_) => continue,
            };
            let id = self.blocks.len();
            let list = match (&what, item) {
                (What::Rule(l), _) => Some(l.clone()),
                (_, Item::At(r)) if r.name == "scope" => None,
                _ => parent.map(|p| Some(p.to_vec())),
            };
            let scoped = match (&what, item) {
                (What::Rule(_), _) => false,
                (_, Item::At(r)) if r.name == "scope" => true,
                _ => scoped,
            };
            self.blocks.push(Block {
                source,
                span,
                body,
                parent: inside,
                head,
                what,
                declarations: Vec::new(),
            });
            self.of.entry(source).or_default().push(id);
            if let Some(p) = inside {
                self.children.entry(p).or_default().push(id);
            }
            let list = list.flatten();
            self.items(source, src, inner, Some(id), list.as_deref(), scoped);
        }
    }

    /// The innermost block at a place, and the declaration there.
    fn at(&self, source: usize, offset: usize) -> Option<(usize, Option<usize>)> {
        let list = self.of.get(&source)?;
        let after = list.partition_point(|b| self.blocks[*b].span.start <= offset);
        let mut b = *list.get(after.checked_sub(1)?)?;
        while self.blocks[b].span.end < offset {
            b = self.blocks[b].parent?;
        }
        let list = &self.blocks[b].declarations;
        let hit =
            |d: &Declared| d.span.start <= offset && offset < d.span.end.max(d.span.start + 1);
        Some((b, list.iter().position(hit)))
    }
}

/// Not a declaration of a rule, but something else in it, such as `@apply`.
const OTHER: usize = usize::MAX;

/// In the files as they were? A block, and a declaration of it or all of it.
type Step = (bool, usize, Option<usize>);

/// What of a block is reached.
#[derive(Default)]
struct Part {
    /// `None` for all of it.
    declarations: Option<BTreeSet<usize>>,
    through: Vec<String>,
}

/// Follows everything from where it starts.
struct Follow<'a> {
    index: &'a Index,
    now: Styles,
    before: Styles,
    out: Impact,
    /// Declarations, or whole blocks, that are reached.
    queue: VecDeque<(Step, Vec<String>)>,
    seen: HashSet<Step>,
    /// Properties and animations that were followed.
    followed: HashSet<(Space, String, Option<String>)>,
    /// Blocks in the order in which they were reached.
    reached: Vec<(bool, usize)>,
    parts: HashMap<(bool, usize), Part>,
    wanted: BTreeMap<(String, Option<String>), (Target, [bool; 3])>,
    open: BTreeSet<String>,
}

enum Target {
    Named(Symbol),
    Tag(String),
}

pub fn impact(index: &Index, starts: &[Start]) -> Impact {
    let mut f = Follow::new(index);
    for s in starts {
        match s {
            Start::Name(s) => f.name(s),
            Start::File(i) => f.file(*i),
            Start::Place(i, at) => f.place(false, *i, *at, Vec::new()),
        }
    }
    f.finish()
}

/// What a change reaches: whatever is not the same as before.
pub fn impact_of(index: &Index, change: &Verified) -> Impact {
    let mut f = Follow::new(index);
    for file in &change.files {
        let now = index.source(&file.path);
        let first = f.out.before.len();
        f.out.before.extend(file.old.iter().cloned());
        for (i, s) in file.old.iter().enumerate() {
            f.before.read(first + i, s);
        }
        let mut go = |at: &At, old: bool| {
            let source = if old { Some(first + at.source) } else { now };
            if let Some(source) = source {
                f.place(old, source, at.span.start, Vec::new());
            }
        };
        match &file.answer {
            Answer::Same => {}
            Answer::Differences(l) => {
                for d in l {
                    match d {
                        Difference::Gone { at, .. } => go(at, true),
                        Difference::New { at, .. } => go(at, false),
                        Difference::Order { first, second, .. } => {
                            go(&first.0, false);
                            go(&second.0, false);
                        }
                        Difference::Layers { .. } => {
                            f.open.insert(format!(
                                "{}: layers are named in another order, which can change \
                                 everything in them",
                                file.path
                            ));
                            break;
                        }
                    }
                }
            }
            Answer::Unclear(why) => {
                if file.path.ends_with(".ubis.css") {
                    f.open
                        .insert(format!("{}: recipes are not followed", file.path));
                    continue;
                }
                f.open
                    .insert(format!("{}: {why}; all of it counts", file.path));
                if let Some(source) = now {
                    f.file(source);
                }
                for i in 0..file.old.len() {
                    f.whole(true, first + i);
                }
            }
        }
    }
    for path in &change.others {
        f.open.insert(format!(
            "{path}: changed outside of its styles, which is not followed"
        ));
    }
    f.finish()
}

impl<'a> Follow<'a> {
    fn new(index: &'a Index) -> Follow<'a> {
        let mut now = Styles::default();
        for (i, s) in index.sources.iter().enumerate() {
            now.read(i, s);
        }
        Follow {
            index,
            now,
            before: Styles::default(),
            out: Impact::default(),
            queue: VecDeque::new(),
            seen: HashSet::new(),
            followed: HashSet::new(),
            reached: Vec::new(),
            parts: HashMap::new(),
            wanted: BTreeMap::new(),
            open: BTreeSet::new(),
        }
    }

    fn styles(&self, old: bool) -> &Styles {
        if old { &self.before } else { &self.now }
    }

    fn push(&mut self, step: Step, through: &[String]) {
        if self.seen.insert(step) {
            self.queue.push_back((step, through.to_vec()));
        }
    }

    /// A block with all that is in it.
    fn block(&mut self, old: bool, b: usize, through: &[String]) {
        let mut all = vec![b];
        while let Some(b) = all.pop() {
            self.push((old, b, None), through);
            let inner = self.styles(old).children.get(&b);
            all.extend(inner.into_iter().flatten());
        }
    }

    fn whole(&mut self, old: bool, source: usize) {
        let list = self.styles(old).of.get(&source).cloned();
        for b in list.unwrap_or_default() {
            self.push((old, b, None), &[]);
        }
    }

    fn file(&mut self, source: usize) {
        self.whole(false, source);
        let path = &self.index.sources[source].path;
        if path.ends_with(".ubis.css") {
            self.open
                .insert(format!("{path}: recipes are not followed"));
        }
    }

    fn name(&mut self, s: &Symbol) {
        match s.space {
            Space::Property | Space::Animation => {
                let places = self.index.certain(s).into_iter();
                self.out.given = places.filter(|p| p.definition).collect();
                self.follow(s, &[]);
            }
            Space::Class | Space::Id => {
                self.want(Target::Named(s.clone()), 0);
                self.classes(s, &[], true);
            }
        }
    }

    /// Whatever is at this place in the styles.
    fn place(&mut self, old: bool, source: usize, offset: usize, through: Vec<String>) {
        let styles = self.styles(old);
        let Some((b, declaration)) = styles.at(source, offset) else {
            return self.beside(old, source, offset);
        };
        let block = &styles.blocks[b];
        if declaration.is_some() {
            return self.push((old, b, declaration), &through);
        }
        if offset < block.body {
            return self.block(old, b, &through);
        }
        if matches!(block.what, What::Rule(_)) {
            return self.push((old, b, Some(OTHER)), &through);
        }
        self.beside(old, source, offset);
    }

    /// An at-rule without a block, or something that is not known.
    fn beside(&mut self, old: bool, source: usize, offset: usize) {
        let file = match old {
            true => &self.out.before[source],
            false => &self.index.sources[source],
        };
        let rest = file.text.get(offset..).unwrap_or("");
        let line = rest.lines().next().unwrap_or("").trim();
        if !line.is_empty() {
            let line: String = line.chars().take(60).collect();
            let text = format!("{}: what `{line}` changes is not followed", file.path);
            self.open.insert(text);
        }
    }

    /// Whatever uses a custom property or an animation.
    fn follow(&mut self, s: &Symbol, through: &[String]) {
        let home = self.index.home(s).map(str::to_string);
        if !self.followed.insert((s.space, s.name.clone(), home)) {
            return;
        }
        let mut chain = through.to_vec();
        chain.push(s.written());
        let places = match self.followed.len() < MAX_SEARCHED {
            true => self.index.places(s),
            false => self.index.certain(s),
        };
        for p in places {
            if p.definition && s.space == Space::Property {
                continue;
            }
            let hit = self.now.at(p.source, p.span.start);
            let hit = hit.filter(|(b, d)| d.is_some() || p.span.start < self.now.blocks[*b].body);
            match hit {
                // `@container style(--x: 1)`, and whatever else names it.
                Some((b, None)) => {
                    let own = matches!(self.now.blocks[b].what, What::Frames(_));
                    let chain = if own { through } else { &chain[..] };
                    self.block(false, b, chain);
                }
                Some((b, d)) => self.push((false, b, d), &chain),
                None if p.form() == Form::Css => {
                    self.beside(false, p.source, p.span.start);
                }
                None => {
                    let of_space = s.space == Space::Property;
                    if of_space {
                        self.out.uses.push((s.written(), p));
                    }
                }
            }
        }
    }

    /// Rules with this class or ID, or what takes its styles by `@apply` or
    /// `composes`.
    fn classes(&mut self, s: &Symbol, through: &[String], defined: bool) {
        let mut chain = through.to_vec();
        chain.push(s.written());
        for p in self.index.certain(s) {
            if self.in_markup(&p) || p.definition && !defined {
                continue;
            }
            let Some((b, d)) = self.now.at(p.source, p.span.start) else {
                continue;
            };
            if p.definition {
                self.block(false, b, through);
                continue;
            }
            // The rule that takes them, whose elements look different then.
            let in_rule = d.is_some() || p.span.start >= self.now.blocks[b].body;
            if in_rule {
                self.push((false, b, d.or(Some(OTHER))), &chain);
            }
        }
    }

    fn finish(mut self) -> Impact {
        while let Some(((old, b, d), through)) = self.queue.pop_front() {
            self.step(old, b, d, &through);
        }
        let reached = std::mem::take(&mut self.reached);
        for (old, b) in reached {
            let part = self.parts.remove(&(old, b)).unwrap_or_default();
            let block = &self.styles(old).blocks[b];
            let declarations = part.declarations.map_or(Vec::new(), |l| {
                let of = l.iter().filter_map(|d| block.declarations.get(*d));
                of.map(|d| d.text.clone()).collect()
            });
            let rule = Rule {
                at: Spot {
                    old,
                    source: block.source,
                    start: block.span.start,
                },
                head: self.head(old, b),
                declarations,
                through: part.through,
            };
            self.out.rules.push(rule);
        }
        let wanted = std::mem::take(&mut self.wanted);
        let search = wanted.len() <= MAX_SEARCHED;
        if !search {
            let text = "there are many names, so places that only may have one are not listed";
            self.open.insert(text.into());
        }
        let mut tagged: Option<HashMap<String, Vec<Place>>> = None;
        for ((name, of), (target, [on, inside, after])) in wanted {
            let places = match &target {
                Target::Named(s) => {
                    let all = if search {
                        self.index.places(s)
                    } else {
                        self.index.certain(s)
                    };
                    all.into_iter().filter(|p| self.in_markup(p)).collect()
                }
                Target::Tag(t) => {
                    let all = tagged.get_or_insert_with(|| all_tags(self.index));
                    all.get(t).cloned().unwrap_or_default()
                }
            };
            self.out.elements.push(Elements {
                name,
                of,
                on,
                inside,
                after,
                places,
            });
        }
        for (why, n) in self.index.skipped() {
            self.open
                .insert(format!("{n} file(s) were not read: {why}"));
        }
        if self
            .index
            .sources
            .iter()
            .any(|s| s.path.ends_with(".ubis.css"))
        {
            self.open
                .insert("recipes in `.ubis.css` files are not followed".into());
        }
        self.out.open = self.open.into_iter().collect();
        self.out
    }

    /// Not in styles, except for those of one element.
    fn in_markup(&self, p: &Place) -> bool {
        let block = self.now.at(p.source, p.span.start);
        let block = block.map(|(b, _)| &self.now.blocks[b].what);
        p.form() != Form::Css
            && !self.index.sources[p.source].path.ends_with(".css")
            && block.is_none_or(|w| matches!(w, What::Inline))
    }

    /// With what is around it.
    fn head(&self, old: bool, b: usize) -> String {
        let blocks = &self.styles(old).blocks;
        let mut heads = vec![blocks[b].head.as_str()];
        let mut at = blocks[b].parent;
        while let Some(p) = at {
            heads.push(&blocks[p].head);
            at = blocks[p].parent;
        }
        heads.reverse();
        heads.join(" / ")
    }

    fn step(&mut self, old: bool, b: usize, d: Option<usize>, through: &[String]) {
        let styles = self.styles(old);
        let block = &styles.blocks[b];
        let list: Vec<&Declared> = match d {
            None => block.declarations.iter().collect(),
            Some(d) => block.declarations.get(d).into_iter().collect(),
        };
        let properties: BTreeSet<String> = list
            .iter()
            .filter(|d| d.name.starts_with("--"))
            .map(|d| d.name.clone())
            .collect();
        // `@apply` stands for others.
        let other = d == Some(OTHER);
        let looks = other || list.iter().any(|d| !d.name.starts_with("--"));
        // What an animation sets can be inherited too.
        let passes = |d: &&Declared| d.name.contains("animation") || inherits(&d.name) != Tri::No;
        let inherited = other || list.iter().any(passes);
        if d.is_some() || !list.is_empty() {
            let part = self.parts.entry((old, b)).or_insert_with(|| {
                self.reached.push((old, b));
                Part {
                    declarations: Some(BTreeSet::new()),
                    through: through.to_vec(),
                }
            });
            match (d.filter(|_| !other), &mut part.declarations) {
                (Some(d), Some(l)) => drop(l.insert(d)),
                _ => part.declarations = None,
            }
        }
        for name in properties {
            let s = self.index.symbol_in(None, Space::Property, &name);
            self.follow(&s, through);
        }
        if looks {
            self.subjects(old, b, inherited, through);
        }
    }

    /// The file as it is now.
    fn present(&self, old: bool, source: usize) -> Option<usize> {
        match old {
            true => self.index.source(&self.out.before[source].path),
            false => Some(source),
        }
    }

    /// The elements that a rule is for.
    fn subjects(&mut self, old: bool, b: usize, inherited: bool, through: &[String]) {
        let styles = self.styles(old);
        let mut at = b;
        while matches!(styles.blocks[at].what, What::Group) {
            match styles.blocks[at].parent {
                Some(p) => at = p,
                None => return,
            }
        }
        // Frames are in no rule, but one of their steps is.
        let mut around = Some(at);
        while let Some(p) = around {
            if let What::Frames(name) = &styles.blocks[p].what {
                let source = self.present(old, styles.blocks[p].source);
                let s = self.index.symbol_in(source, Space::Animation, name);
                self.follow(&s, through);
                return;
            }
            around = styles.blocks[p].parent;
        }
        let block = &styles.blocks[at];
        let source = self.present(old, block.source);
        let mut open = None;
        let mut names: Vec<(Name, usize)> = Vec::new();
        match &block.what {
            What::Rule(Some(l)) => {
                for s in l {
                    if !subject(s, 0, &mut names) {
                        open = Some(format!("`{}` can be any element", self.head(old, at)));
                    }
                }
            }
            What::Rule(None) => {
                let head = self.head(old, at);
                open = Some(format!(
                    "`{head}` is not understood, so its elements are not known"
                ));
            }
            What::Utility(n) => names.push((Name::Class(n.clone()), 0)),
            What::Inline => {
                let span = Span::new(block.body, block.span.end.max(block.body + 1) - 1);
                let place = Place::plain(block.source, span);
                self.out.uses.push(("style".into(), place));
            }
            _ => {
                open = Some(format!("what `{}` changes is not followed", block.head));
            }
        }
        self.open.extend(open);
        for (name, how) in names {
            let (space, n) = match &name {
                Name::Class(n) => (Space::Class, n),
                Name::Id(n) => (Space::Id, n),
                Name::Type(t) => {
                    self.want(Target::Tag(t.clone()), how);
                    if inherited {
                        self.want(Target::Tag(t.clone()), 1);
                    }
                    continue;
                }
            };
            let s = self.index.symbol_in(source, space, n);
            self.want(Target::Named(s.clone()), how);
            if inherited {
                self.want(Target::Named(s.clone()), 1);
            }
            if how == 0 && space == Space::Class {
                self.classes(&s, through, false);
            }
        }
    }

    fn want(&mut self, target: Target, how: usize) {
        let key = match &target {
            Target::Named(s) => (s.written(), self.index.home(s).map(str::to_string)),
            Target::Tag(t) => (format!("<{t}>"), None),
        };
        let entry = self.wanted.entry(key).or_insert((target, [false; 3]));
        entry.1[how] = true;
    }
}

enum Name {
    Class(String),
    Id(String),
    Type(String),
}

/// Names of the elements that a selector is for: 0 for themselves, 1 for what
/// is inside of them, 2 for what comes after. `false` if there is no name.
fn subject(s: &Complex, mut how: usize, out: &mut Vec<(Name, usize)>) -> bool {
    let mut parts = vec![(None, &s.first)];
    parts.extend(s.rest.iter().map(|(c, p)| (Some(*c), p)));
    let kind = parts.last().and_then(|(_, compound)| {
        compound.iter().find_map(|s| match s {
            Simple::Type(n) => Some((Name::Type(n.clone()), how)),
            _ => None,
        })
    });
    for (joined, compound) in parts.into_iter().rev() {
        if named(compound, how, out) {
            return true;
        }
        how = match joined {
            Some(Combinator::Next | Combinator::Later) => 2,
            // Inside of what comes after it.
            _ if how == 2 => 2,
            _ => 1,
        };
    }
    // `.card p` is what is inside of `.card`, but `p` is any.
    let found = kind.is_some();
    out.extend(kind);
    found
}

fn named(compound: &[Simple], how: usize, out: &mut Vec<(Name, usize)>) -> bool {
    let id = compound.iter().find_map(|s| match s {
        Simple::Id(n) => Some(Name::Id(n.clone())),
        _ => None,
    });
    let class = compound.iter().find_map(|s| match s {
        Simple::Class(n) => Some(Name::Class(n.clone())),
        _ => None,
    });
    if let Some(n) = id.or(class) {
        out.push((n, how));
        return true;
    }
    for s in compound {
        let (Simple::Is(l) | Simple::Where(l)) = s else {
            continue;
        };
        let before = out.len();
        if !l.is_empty() && l.iter().all(|s| subject(s, how, out)) {
            return true;
        }
        out.truncate(before);
    }
    false
}

/// Every element in the markup, by its type.
fn all_tags(index: &Index) -> HashMap<String, Vec<Place>> {
    let mut out: HashMap<String, Vec<Place>> = HashMap::new();
    for (i, s) in index.sources.iter().enumerate() {
        if s.path.ends_with(".css") {
            continue;
        }
        for t in tags(&s.text, script(s)) {
            let name = t.name.of(&s.text);
            // `<Button>` is a component.
            let component = !s.path.ends_with(".html") && name.contains(|c: char| c.is_uppercase());
            if !component {
                let place = Place::plain(i, t.name);
                out.entry(name.to_ascii_lowercase())
                    .or_default()
                    .push(place);
            }
        }
    }
    out
}
