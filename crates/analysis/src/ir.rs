//! Flattened, normalized view of stylesheets, in cascade order.

use crate::imports::{Import, Linked};
use crate::matching::{doubts, valid};
use crate::page::Page;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use ubis_cascade::Tri;
use ubis_cascade::condition::{Condition, compatible};
use ubis_cascade::precedence::{Criterion, Layer, Precedence, Proximity, compare};
use ubis_cascade::selector::{Complex, Exclusive, Simple, Witness, intersect_given};
use ubis_syntax::selector::{SCOPE_ROOT, parse_list, parse_scoped, scope_prelude, scope_root};
use ubis_syntax::{
    AtRule, Environment, Item, Sheet, Span, evaluate, evaluate_container, evaluate_supports,
    normalize, parse, parse_condition,
};

#[derive(Clone, Debug)]
pub struct Rule {
    pub source: usize,
    /// Whitespace-normalised selector list as written; nested rules are
    /// prefixed with their parent's text and ` / `.
    pub text: String,
    pub span: Span,
    /// `None` when the selector is invalid or outside the model.
    pub selectors: Option<Vec<Complex>>,
    /// Browsers drop the rule, and what is nested in it.
    pub invalid: bool,
    pub conditions: Vec<Condition>,
    /// Do the conditions hold where the styles are used, not counting
    /// `@scope`? Without conditions: yes.
    pub holds: Tri,
    pub layer: Layer,
    /// Enclosing `@scope` rules, outermost first; `None` where the scope could
    /// not be read.
    pub scopes: Vec<Option<Scope>>,
    /// Enclosing block instance.
    pub block: u32,
    /// The file has a default `@namespace`: elements of others do not match.
    pub namespace: Option<Namespace>,
    /// Not a rule, but the `style` attribute of this element of a page.
    pub element: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    Html,
    Other,
}

/// `@scope (root) to (limit)`. An empty `limit` limits nothing.
#[derive(Clone, Debug)]
pub struct Scope {
    pub root: Vec<Complex>,
    pub limit: Vec<Complex>,
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub rule: usize,
    pub name: String,
    pub value: String,
    pub important: bool,
    pub span: Span,
    pub order: u32,
    pub vars: Vec<VarRef>,
}

#[derive(Clone, Debug)]
pub struct VarRef {
    pub name: String,
    pub has_fallback: bool,
    pub span: Span,
}

/// Names that a layer cannot have.
const WIDE: [&str; 5] = ["inherit", "initial", "unset", "revert", "default"];

/// How the reasons end for an `@import` that browsers do not follow.
pub const IGNORED: &str = "is ignored by browsers";

/// The reason given for every `@import` that browsers follow.
pub const NOT_LOADED: &str = "@import target is not loaded";

/// Something the analysis skipped, so reports can say what they cover.
#[derive(Clone, Debug)]
pub struct Unmodeled {
    pub source: usize,
    pub span: Span,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct Ir {
    pub rules: Vec<Rule>,
    pub decls: Vec<Decl>,
    pub unmodeled: Vec<Unmodeled>,
    /// Parts of selectors that the browser is said to know, or not to.
    pub known: Vec<(String, bool)>,
    /// It is said to know all others.
    pub modern: bool,
    /// All that is said about where the page is shown.
    pub given: Option<Environment>,
    /// Some custom properties have a syntax, and do not take every value.
    pub registered: bool,
    /// Elements of a page with a `style` attribute that cannot be read.
    pub unclear: Vec<usize>,
    /// Each layer where it is named: its path, and what is around that.
    pub layers: Vec<(String, String)>,
    /// The path of the layer of each rule.
    pub layer_of: Vec<Option<String>>,
    /// How many declarations and mentions of layers come before each of
    /// `unmodeled`.
    pub before: Vec<(usize, usize)>,
}

/// `sheets` are taken in order, as if concatenated.
pub fn build(sheets: &[(&str, &Sheet)]) -> Ir {
    build_in(sheets, &all(sheets), &BTreeMap::new(), None)
}

/// Like [`build`], for one browser window. Declarations keep their places,
/// also where they cannot apply.
pub fn build_for(sheets: &[(&str, &Sheet)], given: &Environment) -> Ir {
    build_in(sheets, &all(sheets), &BTreeMap::new(), Some(given))
}

/// Like [`build_for`], with what the stylesheets import in its place.
pub fn build_linked(linked: &Linked, given: &Environment) -> Ir {
    build_files(linked, Some(given))
}

/// Like [`build`], with what the stylesheets import in its place.
pub fn build_imported(linked: &Linked) -> Ir {
    build_files(linked, None)
}

/// Like [`build_imported`], for each stylesheet of a page as if it were the
/// only one. In what order a page loads them is often not known, and then the
/// order of their layers is not either.
pub fn build_each(linked: &Linked) -> Vec<Ir> {
    let sheets = pairs(linked);
    let hints = Hints::new(&sheets);
    let one = |r: &usize| build_with(&sheets, &[*r], &linked.links, None, hints);
    linked.roots.iter().map(one).collect()
}

fn pairs(linked: &Linked) -> Vec<(&str, &Sheet)> {
    let texts = linked.sources.iter().map(|s| s.text.as_str());
    texts.zip(&linked.sheets).collect()
}

fn build_files(linked: &Linked, given: Option<&Environment>) -> Ir {
    build_in(&pairs(linked), &linked.roots, &linked.links, given)
}

fn all(sheets: &[(&str, &Sheet)]) -> Vec<usize> {
    (0..sheets.len()).collect()
}

/// Files can import each other many times. This is how much is read again, in
/// bytes, counting some for every import.
const MAX_REPEATED: usize = 1 << 19;

/// What a glance at all stylesheets says.
#[derive(Clone, Copy)]
struct Hints {
    registered: bool,
    horizontal: bool,
}

impl Hints {
    fn new(sheets: &[(&str, &Sheet)]) -> Hints {
        let has = |what| sheets.iter().any(|s| s.0.contains(what));
        Hints {
            // The value of a registered property can be written in more ways.
            registered: has("@property"),
            // Vertical text needs this, which no browser sets by itself.
            horizontal: !has("writing-mode"),
        }
    }
}

fn build_in(
    sheets: &[(&str, &Sheet)],
    roots: &[usize],
    links: &BTreeMap<(usize, usize), usize>,
    given: Option<&Environment>,
) -> Ir {
    build_with(sheets, roots, links, given, Hints::new(sheets))
}

fn build_with(
    sheets: &[(&str, &Sheet)],
    roots: &[usize],
    links: &BTreeMap<(usize, usize), usize>,
    given: Option<&Environment>,
    hints: Hints,
) -> Ir {
    let mut known = Vec::new();
    for (selector, on) in given.iter().flat_map(|g| g.selectors()) {
        let mut parts = Vec::new();
        for s in parse_list(selector, None).iter().flatten() {
            doubts(s, &mut parts);
        }
        // With two, nobody can say which one is missing.
        if on || parts.len() == 1 {
            known.extend(parts.into_iter().map(|p| (p, on)));
        }
    }
    let mut b = Builder {
        given,
        sheets,
        links,
        registered: hints.registered,
        horizontal: hints.horizontal,
        source: 0,
        src: "",
        ir: Ir::default(),
        layers: Vec::new(),
        rule_layers: Vec::new(),
        imports: false,
        late: false,
        began: Tri::No,
        doubt: false,
        namespace: None,
        blocks: 0,
        stack: Vec::new(),
        seen: BTreeSet::new(),
        repeated: 0,
    };
    for &source in roots {
        let (src, sheet) = sheets[source];
        b.source = source;
        b.src = src;
        b.blocks += 1;
        let root = Ctx {
            parent: None,
            conditions: Vec::new(),
            holds: Tri::Yes,
            layer: None,
            scopes: Vec::new(),
            block: b.blocks,
            top: true,
            bare: false,
        };
        b.late = false;
        b.began = Tri::No;
        b.doubt = false;
        b.namespace = None;
        b.stack = vec![source];
        b.items(&sheet.items, &root, sheet);
    }
    let mut ir = b.finish();
    ir.known = known;
    ir.registered = hints.registered;
    ir.modern = given.is_some_and(Environment::modern);
    ir.given = given.cloned();
    ir
}

#[derive(Clone)]
struct Ctx {
    parent: Option<(usize, Option<Vec<Complex>>)>,
    conditions: Vec<Condition>,
    holds: Tri,
    layer: Option<usize>,
    scopes: Vec<Option<Scope>>,
    block: u32,
    /// Not in any rule of its file.
    top: bool,
    /// Directly in `@scope`, where all browsers take declarations.
    bare: bool,
}

/// `@media` and the like in `@scope`, with declarations or a `;` directly in
/// it. Chromium skips them, and the rule after them.
fn uneven(r: &AtRule, sheet: &Sheet, ctx: &Ctx) -> bool {
    !ctx.scopes.is_empty() && ctx.parent.is_none() && r.name != "scope" && loose(r, sheet)
}

fn loose(r: &AtRule, sheet: &Sheet) -> bool {
    use ubis_syntax::Kind;
    let Some(body) = r.body else { return false };
    let from = sheet.tokens.partition_point(|t| t.span.start < body.start);
    let inside = sheet.tokens[from..].iter();
    let mut depth = 0usize;
    let semicolon = inside.take_while(|t| t.span.start < body.end).any(|t| {
        match t.kind {
            Kind::Open(_) | Kind::Function(_) => depth += 1,
            Kind::Close(_) => depth = depth.saturating_sub(1),
            // Those at the end of `@layer a;` are not known apart.
            Kind::Semicolon => return depth == 0,
            _ => {}
        }
        false
    });
    let rule = |i: &Item| matches!(i, Item::Style(_) | Item::At(_));
    semicolon || !r.items.iter().all(rule)
}

/// Is there one of these in a stylesheet? Then browsers read it differently.
pub fn differs(items: &[Item], sheet: &Sheet, scoped: bool) -> bool {
    items.iter().any(|i| match i {
        Item::Style(r) => differs(&r.items, sheet, false),
        Item::At(r) if r.name == "scope" => {
            r.items.iter().any(|i| matches!(i, Item::Invalid(_))) || differs(&r.items, sheet, true)
        }
        Item::At(r) => {
            let group = matches!(
                r.name.as_str(),
                "media" | "supports" | "container" | "layer" | "starting-style"
            );
            group && (scoped && loose(r, sheet) || differs(&r.items, sheet, scoped))
        }
        _ => false,
    })
}

impl Ctx {
    /// Does something here depend on more than the order of the files?
    fn open(&self) -> bool {
        self.holds != Tri::Yes || !self.scopes.is_empty()
    }
}

/// Certainly valid in any browser: types, classes, IDs and combinators.
fn plain(selector: &str) -> bool {
    let simple =
        |c: char| c.is_ascii_alphanumeric() || c.is_ascii_whitespace() || "-_.#>+~*,".contains(c);
    selector.chars().all(simple) && parse_list(selector, None).is_ok()
}

/// Certainly valid names of layers.
fn names(prelude: &str) -> bool {
    let part = |n: &str| {
        let n = n.trim();
        n.starts_with(|c: char| c.is_ascii_alphabetic())
            && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !WIDE.contains(&n.to_ascii_lowercase().as_str())
    };
    prelude.split([',', '.']).all(part)
}

/// The namespace of names without a prefix, if this sets it.
fn default_namespace(prelude: &str) -> Option<Namespace> {
    use ubis_syntax::Kind;
    let blank = |k: &Kind| matches!(k, Kind::Whitespace | Kind::Comment);
    let tokens = ubis_syntax::lex(prelude).tokens;
    match tokens.iter().map(|t| &t.kind).find(|k| !blank(k))? {
        Kind::Ident(_) => None,
        Kind::String(u) | Kind::Url(u) if u == "http://www.w3.org/1999/xhtml" => {
            Some(Namespace::Html)
        }
        _ => Some(Namespace::Other),
    }
}

/// `svg url(…)` or only the address.
fn namespace(prelude: &str) -> bool {
    use ubis_syntax::Kind;
    let blank = |k: &Kind| matches!(k, Kind::Whitespace | Kind::Comment);
    let tokens = ubis_syntax::lex(prelude).tokens;
    let kinds: Vec<_> = tokens
        .iter()
        .map(|t| &t.kind)
        .filter(|k| !blank(k))
        .collect();
    matches!(
        kinds[..],
        [Kind::String(_) | Kind::Url(_)] | [Kind::Ident(_), Kind::String(_) | Kind::Url(_)]
    )
}

struct LayerNode {
    name: String,
    parent: Option<usize>,
    /// First named where that may not count, or after unknown styles that may
    /// have named it earlier.
    conditional: bool,
}

struct Builder<'a> {
    given: Option<&'a Environment>,
    sheets: &'a [(&'a str, &'a Sheet)],
    links: &'a BTreeMap<(usize, usize), usize>,
    horizontal: bool,
    registered: bool,
    source: usize,
    src: &'a str,
    ir: Ir,
    layers: Vec<LayerNode>,
    rule_layers: Vec<Option<usize>>,
    /// An `@import` that browsers follow. What it brings is not known.
    imports: bool,
    /// Something came that makes a later `@import` in this file invalid.
    late: bool,
    /// There was an `@import`. The next `@layer` statement is the last that can
    /// stand before others. Some browsers do not count one whose `supports()`
    /// does not hold.
    began: Tri,
    /// Something came that perhaps does.
    doubt: bool,
    namespace: Option<Namespace>,
    blocks: u32,
    /// Files that are being imported, from the outside in.
    stack: Vec<usize>,
    seen: BTreeSet<usize>,
    repeated: usize,
}

impl Builder<'_> {
    fn items(&mut self, items: &[Item], ctx: &Ctx, sheet: &Sheet) {
        for item in items {
            match item {
                Item::Declaration(d) => {
                    let rule = match &ctx.parent {
                        Some((rule, _)) => *rule,
                        None if ctx.scopes.is_empty() => {
                            self.doubt = true;
                            self.skip(d.span, "declaration outside a style rule");
                            continue;
                        }
                        None => self.scope_rule(d.span, ctx),
                    };
                    // Declarations inside a nested group rule belong to a
                    // copy of the parent rule with extra conditions.
                    let rule = if self.ir.rules[rule].block == ctx.block
                        || self.ir.rules[rule].conditions == ctx.conditions
                    {
                        rule
                    } else {
                        let r = Rule {
                            conditions: ctx.conditions.clone(),
                            holds: ctx.holds,
                            scopes: ctx.scopes.clone(),
                            block: ctx.block,
                            ..self.ir.rules[rule].clone()
                        };
                        match self.ir.rules.last() {
                            Some(l) if l.block == r.block && l.text == r.text => {
                                self.ir.rules.len() - 1
                            }
                            _ => self.push_rule(r, ctx.layer),
                        }
                    };
                    let order = self.ir.decls.len() as u32;
                    self.ir.decls.push(Decl {
                        rule,
                        name: d.name.clone(),
                        value: normalize(d.value.of(self.src)),
                        important: d.important,
                        span: d.span,
                        order,
                        vars: var_refs(&sheet.tokens[d.value_tokens.clone()]),
                    });
                }
                Item::Style(r) => {
                    let text = r.prelude.of(self.src);
                    if ctx.top && !self.late {
                        match parse_list(text, None) {
                            Ok(l) if plain(text) || l.iter().all(valid) => self.late = true,
                            Err(e) if e.invalid => {}
                            _ => self.doubt = true,
                        }
                    }
                    let parent = ctx.parent.as_ref().map(|p| p.1.as_deref());
                    let selectors = match parent {
                        None if !ctx.scopes.is_empty() => parse_scoped(text),
                        None => parse_list(text, None),
                        Some(Some(p)) => parse_list(text, Some(p)),
                        // Unknown parent: keep the shape, mark it opaque.
                        Some(None) => parse_list(text, Some(&[unknown()])),
                    };
                    if let Err(e) = &selectors {
                        self.skip(r.prelude, &format!("selector not modeled: {}", e.message));
                    }
                    let rule = Rule {
                        source: self.source,
                        // The same nested text under another parent is another
                        // selector, so the parent is part of the identity.
                        text: match &ctx.parent {
                            Some((p, _)) => {
                                format!("{} / {}", self.ir.rules[*p].text, normalize(text))
                            }
                            None => normalize(text),
                        },
                        span: r.prelude,
                        invalid: selectors.as_ref().is_err_and(|e| e.invalid)
                            || matches!(&ctx.parent, Some((p, _)) if self.ir.rules[*p].invalid),
                        selectors: selectors.ok(),
                        conditions: ctx.conditions.clone(),
                        layer: Layer::Unlayered,
                        holds: ctx.holds,
                        scopes: ctx.scopes.clone(),
                        block: ctx.block,
                        namespace: self.namespace,
                        element: None,
                    };
                    let selectors = rule.selectors.clone();
                    let i = self.push_rule(rule, ctx.layer);
                    // Children live in the rule's own block, but the rule's
                    // declarations keep the rule.
                    let inner = Ctx {
                        parent: Some((i, selectors)),
                        top: false,
                        ..ctx.clone()
                    };
                    self.items(&r.items, &inner, sheet);
                }
                Item::At(r) => {
                    let prelude = r.prelude.of(self.src);
                    self.doubt |= match r.name.as_str() {
                        "import" | "charset" => false,
                        "layer" => r.body.is_some() || self.began != Tri::No,
                        _ => true,
                    };
                    self.late |= match (r.name.as_str(), r.body.is_some()) {
                        ("namespace", false) => namespace(prelude),
                        ("layer", false) => self.began == Tri::Yes && names(prelude),
                        (_, false) => false,
                        (name, true) => match name {
                            "media" | "font-face" => true,
                            // Not a keyword such as `inherit`, which is no name.
                            "layer" => {
                                prelude.trim().chars().all(|c| c.is_ascii_alphanumeric())
                                    && prelude
                                        .trim()
                                        .starts_with(|c: char| c.is_ascii_alphabetic())
                                    && !WIDE.contains(&prelude.trim().to_ascii_lowercase().as_str())
                            }
                            _ => false,
                        },
                    };
                    self.blocks += 1;
                    let mut inner = Ctx {
                        block: self.blocks,
                        top: false,
                        bare: false,
                        ..ctx.clone()
                    };
                    if uneven(r, sheet, ctx) {
                        inner.holds = inner.holds.and(Tri::Unknown);
                    }
                    match (r.name.as_str(), r.body.is_some()) {
                        ("media" | "supports" | "container", true) => {
                            inner.conditions.push(parse_condition(&r.name, prelude));
                            inner.holds = inner.holds.and(match (self.given, r.name.as_str()) {
                                (None, _) => Tri::Unknown,
                                (Some(given), "media") => evaluate(prelude, given),
                                (Some(given), "supports") => evaluate_supports(prelude, given),
                                (Some(given), _) => evaluate_container(
                                    prelude,
                                    given,
                                    self.horizontal,
                                    self.registered,
                                ),
                            });
                            self.items(&r.items, &inner, sheet);
                        }
                        ("layer", true) => {
                            // Names count only where the conditions hold.
                            if ctx.holds != Tri::No {
                                let name = normalize(prelude);
                                inner.layer = Some(self.layer(&name, ctx.layer, ctx.open(), ctx));
                            }
                            self.items(&r.items, &inner, sheet);
                        }
                        ("layer", false) => {
                            for name in prelude.split(',').filter(|_| ctx.holds != Tri::No) {
                                self.layer(&normalize(name), ctx.layer, ctx.open(), ctx);
                            }
                        }
                        ("scope", true) => {
                            let list = |t: Option<&str>, parse: fn(&str) -> _| match t {
                                Some(t) => parse(t),
                                None => Ok(Vec::new()),
                            };
                            let scope = scope_prelude(prelude).and_then(|(root, limit)| {
                                // Without a root it is the parent of `<style>`.
                                let root = root?;
                                let root = match &ctx.parent {
                                    Some((_, parent)) => parse_list(root, Some(parent.as_ref()?)),
                                    // Relative to the scope around this one.
                                    None if !ctx.scopes.is_empty() => parse_scoped(root),
                                    None => parse_list(root, None),
                                };
                                Some(Scope {
                                    root: root.ok()?,
                                    limit: list(limit, parse_scoped).ok()?,
                                })
                            });
                            inner.scopes.push(scope);
                            // Rules in here are relative to the scope instead.
                            inner.parent = None;
                            inner.conditions.push(Condition {
                                text: format!("@scope {}", normalize(prelude)),
                                terms: None,
                            });
                            inner.bare = true;
                            self.skip(r.name_span, "@scope limits and proximity");
                            self.items(&r.items, &inner, sheet);
                        }
                        ("import", _) if self.late || !ctx.top => {
                            self.skip(r.span, "@import after other rules is ignored by browsers");
                        }
                        ("import", true) => {
                            self.skip(r.span, "@import with a block is ignored by browsers");
                        }
                        ("import", false) => self.import(r.span, prelude, ctx),
                        ("namespace", false) if ctx.top => {
                            self.namespace = default_namespace(prelude).or(self.namespace);
                        }
                        ("charset" | "keyframes" | "font-face" | "property", _)
                        | ("-webkit-keyframes" | "counter-style" | "namespace", _) => {}
                        (name, _) => {
                            let reason = format!("@{name} is not modeled");
                            self.skip(r.span, &reason);
                        }
                    }
                }
                Item::Invalid(_) => self.doubt = true,
            }
        }
    }

    /// Everything in the imported file comes in this place, under the
    /// conditions and in the layer of the import.
    fn import(&mut self, span: Span, prelude: &str, ctx: &Ctx) {
        let link = self.links.get(&(self.source, span.start)).copied();
        let Some(import) = Import::read(prelude) else {
            self.skip(span, "@import without an address is ignored by browsers");
            return;
        };
        let counts = match (&import.supports, self.given) {
            (None, _) => Tri::Yes,
            (Some(test), Some(g)) if evaluate_supports(test, g) == Tri::Yes => Tri::Yes,
            _ => Tri::Unknown,
        };
        self.began = self.began.or(counts);
        let mut inner = Ctx {
            block: self.blocks,
            ..ctx.clone()
        };
        if self.doubt {
            inner.holds = inner.holds.and(Tri::Unknown);
        }
        // Where a query does not hold, the layer is not named either. Browsers
        // differ on this for `supports()`.
        let mut named = inner.holds;
        if !import.media.is_empty() {
            let c = parse_condition("media", &import.media);
            inner.conditions.push(c);
            let holds = self
                .given
                .map_or(Tri::Unknown, |g| evaluate(&import.media, g));
            inner.holds = inner.holds.and(holds);
            named = named.and(holds);
        }
        if let Some(test) = &import.supports {
            inner.conditions.push(parse_condition("supports", test));
            let holds = self
                .given
                .map_or(Tri::Unknown, |g| evaluate_supports(test, g));
            inner.holds = inner.holds.and(holds);
            if holds != Tri::Yes {
                named = named.and(Tri::Unknown);
            }
        }
        // Browsers do not load a file in itself.
        let circle = link.is_some_and(|l| self.stack.contains(&l));
        if circle {
            named = named.and(Tri::Unknown);
        }
        if let Some(name) = &import.layer
            && named != Tri::No
        {
            let open = named != Tri::Yes || ctx.open();
            let layer = self.layer(name, ctx.layer, open, &inner);
            inner.layer = Some(layer);
        }
        if circle {
            return;
        }
        let Some(to) = link.filter(|_| self.repeated < MAX_REPEATED) else {
            // What it brings can name layers only in its own.
            self.imports |= import.layer.is_none() && named != Tri::No;
            self.skip(span, NOT_LOADED);
            return;
        };
        if !self.seen.insert(to) {
            self.repeated += 1000 + self.sheets[to].0.len();
        }
        self.stack.push(to);
        let (src, sheet) = self.sheets[to];
        let before = (self.source, self.src, self.late, self.doubt);
        let began = std::mem::replace(&mut self.began, Tri::No);
        let namespace = self.namespace.take();
        (self.source, self.src, self.late, self.doubt) = (to, src, false, false);
        self.items(&sheet.items, &inner, sheet);
        (self.source, self.src, self.late, self.doubt) = before;
        self.namespace = namespace;
        self.began = began;
        self.stack.pop();
    }

    /// The rule for declarations directly in `@scope`, which are for its root.
    fn scope_rule(&mut self, span: Span, ctx: &Ctx) -> usize {
        match self.ir.rules.last() {
            Some(l) if l.block == ctx.block && l.text == SCOPE_ROOT => {
                return self.ir.rules.len() - 1;
            }
            _ => {}
        }
        let rule = Rule {
            source: self.source,
            text: SCOPE_ROOT.into(),
            span,
            // In `@media` and the like, Chromium skips them.
            selectors: ctx.bare.then(|| vec![scope_root()]),
            invalid: false,
            conditions: ctx.conditions.clone(),
            holds: ctx.holds,
            layer: Layer::Unlayered,
            scopes: ctx.scopes.clone(),
            block: ctx.block,
            namespace: self.namespace,
            element: None,
        };
        self.push_rule(rule, ctx.layer)
    }

    fn push_rule(&mut self, rule: Rule, layer: Option<usize>) -> usize {
        self.ir.rules.push(rule);
        self.rule_layers.push(layer);
        self.ir.rules.len() - 1
    }

    fn skip(&mut self, span: Span, reason: &str) {
        let before = (self.ir.decls.len(), self.ir.layers.len());
        self.ir.before.push(before);
        self.ir.unmodeled.push(Unmodeled {
            source: self.source,
            span,
            reason: reason.into(),
        });
    }

    /// Register a possibly dotted layer name; returns the innermost layer.
    fn layer(&mut self, name: &str, parent: Option<usize>, conditional: bool, ctx: &Ctx) -> usize {
        let mut at = parent;
        for part in name.split('.') {
            let part = part.trim();
            let found = (!part.is_empty())
                .then(|| {
                    self.layers
                        .iter()
                        .position(|l| l.parent == at && l.name == part)
                })
                .flatten();
            at = Some(found.unwrap_or_else(|| {
                self.layers.push(LayerNode {
                    name: part.into(),
                    parent: at,
                    conditional: conditional || self.imports,
                });
                self.layers.len() - 1
            }));
        }
        let at = at.unwrap_or(0);
        let conditions = ctx.conditions.iter().map(|c| c.text.as_str());
        let rule = ctx
            .parent
            .iter()
            .map(|(r, _)| self.ir.rules[*r].text.as_str());
        let around: Vec<&str> = conditions.chain(rule).collect();
        let mention = (self.path(at), around.join(" "));
        self.ir.layers.push(mention);
        at
    }

    /// Layers without a name are told apart by their number.
    fn path(&self, layer: usize) -> String {
        let node = &self.layers[layer];
        let name = match node.name.is_empty() {
            true => format!("<{layer}>"),
            false => node.name.clone(),
        };
        match node.parent {
            Some(p) => format!("{}.{name}", self.path(p)),
            None => name,
        }
    }

    fn finish(mut self) -> Ir {
        // Sublayers first, then the layer's own rules.
        fn visit(layers: &[LayerNode], at: Option<usize>, order: &mut Vec<usize>) {
            for i in 0..layers.len() {
                if layers[i].parent == at {
                    visit(layers, Some(i), order);
                    order.push(i);
                }
            }
        }
        let mut order = Vec::new();
        visit(&self.layers, None, &mut order);
        let known = |mut i: usize| loop {
            if self.layers[i].conditional {
                return false;
            }
            match self.layers[i].parent {
                Some(p) => i = p,
                None => return true,
            }
        };
        for (rule, layer) in self.ir.rules.iter_mut().zip(&self.rule_layers) {
            if let Some(l) = *layer {
                let rank = order.iter().position(|o| *o == l).unwrap_or(0) as u32;
                rule.layer = if known(l) {
                    Layer::Ranked(rank)
                } else {
                    Layer::Unordered(l as u32)
                };
            }
        }
        let paths = self.rule_layers.iter().map(|l| l.map(|l| self.path(l)));
        self.ir.layer_of = paths.collect();
        self.ir
    }
}

fn unknown() -> Complex {
    Complex::simple(vec![Simple::Opaque {
        text: "?".into(),
        specificity: None,
    }])
}

pub fn var_refs(tokens: &[ubis_syntax::Token]) -> Vec<VarRef> {
    use ubis_syntax::Kind;
    let mut out = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        if !matches!(&t.kind, Kind::Function(f) if f.eq_ignore_ascii_case("var")) {
            continue;
        }
        let mut rest = tokens[i + 1..]
            .iter()
            .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment));
        if let Some(ubis_syntax::Token {
            kind: Kind::Ident(name),
            span,
        }) = rest.next()
        {
            let has_fallback = matches!(rest.next(), Some(t) if t.kind == Kind::Comma);
            out.push(VarRef {
                name: name.clone(),
                has_fallback,
                span: *span,
            });
        }
    }
    out
}

/// What happens when two declarations meet on one element.
#[derive(Clone, Debug)]
pub struct Competition {
    /// Whether they can both apply to one element at one time.
    pub together: Tri,
    pub witness: Option<Witness>,
    /// `Greater`: the first wins. `None` when it depends on which selector of
    /// a list matched, or on something outside the model.
    pub winner: Option<(Ordering, Criterion)>,
}

impl Ir {
    pub fn rule_of(&self, d: &Decl) -> &Rule {
        &self.rules[d.rule]
    }

    /// Adds what is in the `style` attributes of a page.
    pub fn attach(&mut self, page: &Page) {
        for (n, node) in page.nodes.iter().enumerate() {
            let e = &node.element;
            let Some((name, value)) = e.attrs.iter().find(|a| a.0.eq_ignore_ascii_case("style"))
            else {
                continue;
            };
            let text = format!("*{{{value}}}");
            let sheet = parse(&text);
            let inside = match &sheet.items[..] {
                [Item::Style(r)] if !value.contains(['{', '}']) => &r.items[..],
                _ => &[],
            };
            // Browsers skip what they cannot read.
            let plain = |i: &Item| matches!(i, Item::Declaration(_) | Item::Invalid(_));
            let closed = sheet.unclosed.is_empty() && !value.contains(['{', '}']);
            if e.unclear.contains(name) || !closed || !inside.iter().all(plain) {
                self.unclear.push(n);
                continue;
            }
            let rule = self.rules.len();
            self.rules.push(Rule {
                source: usize::MAX,
                text: "style attribute".into(),
                span: Span::default(),
                selectors: Some(vec![Complex::simple(vec![Simple::Universal])]),
                invalid: false,
                conditions: Vec::new(),
                holds: Tri::Yes,
                layer: Layer::Attached,
                scopes: Vec::new(),
                block: u32::MAX,
                namespace: None,
                element: Some(n),
            });
            for item in inside {
                let Item::Declaration(d) = item else { continue };
                self.decls.push(Decl {
                    rule,
                    name: d.name.clone(),
                    value: normalize(d.value.of(&text)),
                    important: d.important,
                    span: Span::default(),
                    order: self.decls.len() as u32,
                    vars: var_refs(&sheet.tokens[d.value_tokens.clone()]),
                });
                if d.name.ends_with("writing-mode") {
                    // Then the sides of a container may be others.
                    let sides = |r: &&mut Rule| {
                        let mut c = r.conditions.iter();
                        c.any(|c| c.text.contains("inline-size") || c.text.contains("block-size"))
                    };
                    let asking = self.rules.iter_mut().filter(sides);
                    asking.for_each(|r| r.holds = Tri::Unknown);
                }
            }
        }
    }

    pub fn precedence(&self, d: &Decl, selector: &Complex) -> Precedence {
        let r = self.rule_of(d);
        Precedence {
            important: d.important,
            layer: r.layer,
            specificity: selector.specificity(),
            proximity: if r.scopes.is_empty() {
                Proximity::Unscoped
            } else {
                Proximity::Unknown
            },
            order: d.order,
        }
    }

    /// Does not look at the property names; see `property::overlap`.
    pub fn compete(&self, a: &Decl, b: &Decl) -> Competition {
        self.compete_given(a, b, &[])
    }

    /// Like [`Ir::compete`], for documents that keep the contract.
    pub fn compete_given(&self, a: &Decl, b: &Decl, contract: &[Exclusive]) -> Competition {
        let (ra, rb) = (self.rule_of(a), self.rule_of(b));
        let env = compatible(&ra.conditions, &rb.conditions);
        let none = |together| Competition {
            together,
            witness: None,
            winner: None,
        };
        if env == Tri::No {
            return none(Tri::No);
        }
        let (Some(sa), Some(sb)) = (&ra.selectors, &rb.selectors) else {
            return none(Tri::Unknown);
        };
        let mut out = none(Tri::No);
        let mut winners = Vec::new();
        for x in sa {
            for y in sb {
                let hit = intersect_given(x, y, contract);
                if hit.result == Tri::No {
                    continue;
                }
                out.together = out.together.or(hit.result);
                out.witness = out.witness.or(hit.witness);
                winners.push(compare(&self.precedence(a, x), &self.precedence(b, y)));
            }
        }
        if let Some(first) = winners.first().copied().flatten()
            && winners.iter().all(|w| w.is_some_and(|w| w.0 == first.0))
        {
            out.winner = Some(first);
        }
        out.together = out.together.and(env);
        if out.together != Tri::Yes {
            out.witness = None;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_syntax::parse;

    fn ir(src: &str) -> Ir {
        build(&[(src, &parse(src))])
    }
    fn meet(src: &str) -> (Tri, Option<(Ordering, Criterion)>) {
        let ir = ir(src);
        let n = ir.decls.len();
        let c = ir.compete(&ir.decls[n - 2], &ir.decls[n - 1]);
        (c.together, c.winner)
    }

    #[test]
    fn competition() {
        use Criterion::*;
        use Ordering::*;
        assert_eq!(meet(".a{x:1} .b{x:2}"), (Tri::Yes, Some((Less, Order))));
        assert_eq!(
            meet("#a{x:1} .b{x:2}"),
            (Tri::Yes, Some((Greater, Specificity)))
        );
        assert_eq!(
            meet("@layer p,q; @layer q{.a{x:1}} @layer p{#b{x:2}}"),
            (Tri::Yes, Some((Greater, Layer)))
        );
        assert_eq!(
            meet("@layer p,q; @layer q{.a{x:1!important}} @layer p{.b{x:2!important}}"),
            (Tri::Yes, Some((Less, Layer)))
        );
        // Which selector of the list matched decides the winner.
        assert_eq!(meet("#a,.c{x:1} .b{x:2}").1, None);
        assert_eq!(
            meet("@media print{.a{x:1}} @media screen{.b{x:2}}").0,
            Tri::No
        );
    }

    #[test]
    fn layer_order_details() {
        // A layer's own rules beat its sublayers'.
        assert_eq!(
            meet("@layer p{@layer q{.a{x:1}} .b{x:2}}").1,
            Some((Ordering::Less, Criterion::Layer))
        );
        assert_eq!(
            meet("@layer p.q{.a{x:1}} @layer p{.b{x:2}}").1,
            Some((Ordering::Less, Criterion::Layer))
        );
        // Two anonymous layers are different layers.
        assert_eq!(
            meet("@layer{.a{x:1}} @layer{.b{x:2}}").1,
            Some((Ordering::Less, Criterion::Layer))
        );
        // First named under a condition, or after an import: order unknown.
        assert_eq!(
            meet("@media print{@layer q;} @layer p{.a{x:1}} @layer q{.b{x:2}}").1,
            None
        );
        assert_eq!(
            meet("@import 'x'; @layer p{.a{x:1}} @layer q{.b{x:2}}").1,
            None
        );
    }

    #[test]
    fn nesting_and_group_rules() {
        let i = ir(".a{x:1; &:hover{x:2} @media print{x:3; &.b{x:4}} x:5}");
        let show: Vec<_> = i
            .decls
            .iter()
            .map(|d| {
                let r = i.rule_of(d);
                format!(
                    "{}{}{}",
                    d.value,
                    r.selectors.as_ref().unwrap()[0].specificity().unwrap(),
                    r.conditions.len()
                )
            })
            .collect();
        assert_eq!(
            show,
            [
                "1(0,1,0)0",
                "2(0,2,0)0",
                "3(0,1,0)1",
                "4(0,2,0)1",
                "5(0,1,0)0"
            ]
        );
    }

    /// Values with their conditions and whether they hold, in cascade order.
    fn linked(files: &[(&str, &str)]) -> String {
        let source = |f: &(&str, &str)| crate::Source {
            path: f.0.into(),
            text: f.1.into(),
        };
        let read = |_: &str, url: &str| files.iter().find(|f| f.0 == url).map(source);
        let l = crate::imports::link(vec![source(&files[0])], &read);
        let mut given = Environment::default();
        given.add("screen").unwrap();
        given.add_supports("not display: nope").unwrap();
        let ir = build_linked(&l, &given);
        let one = |d: &Decl| {
            let r = ir.rule_of(d);
            let layer = match r.layer {
                Layer::Unlayered => "-".to_string(),
                Layer::Ranked(n) => n.to_string(),
                Layer::Unordered(_) => "?".to_string(),
                Layer::Attached => "!".to_string(),
            };
            format!("{} {layer} {}", d.value, r.holds.as_str())
        };
        ir.decls.iter().map(one).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn imported_files() {
        let a = ("a", ".a{top:1}");
        for (css, want) in [
            ("@import 'a'; .a{top:2}", "1 - yes, 2 - yes"),
            (
                "@import 'a' layer(q); @layer p{.a{top:2}}",
                "1 0 yes, 2 1 yes",
            ),
            ("@import 'a' print; .a{top:2}", "1 - no, 2 - yes"),
            ("@import 'a' supports(display: nope);", "1 - no"),
            ("@import 'a' supports(display: grid) screen;", "1 - unknown"),
            // Where the query does not hold, the layer has no name yet.
            (
                "@import 'a' layer(q) print; @layer p{.a{top:2}} @layer q{.a{top:3}}",
                "1 - no, 2 0 yes, 3 1 yes",
            ),
            // Browsers differ on this.
            (
                "@import 'a' layer(q) supports(display: nope); @layer p{.a{top:2}} @layer q{.a{top:3}}",
                "1 ? no, 2 1 yes, 3 ? yes",
            ),
            // A file that is missing names its layer all the same.
            (
                "@import 'x' layer(q); @layer p{.a{top:2}} @layer q{.a{top:3}}",
                "2 1 yes, 3 0 yes",
            ),
            ("@import 'x'; @layer p{.a{top:2}}", "2 ? yes"),
            // Too late, or perhaps.
            (".a{top:2} @import 'a';", "2 - yes"),
            ("@import 'a'; @layer x; @import 'a';", "1 - yes"),
            (
                "@import 'x' supports(display: nope); @layer y; @import 'a';",
                "1 - unknown",
            ),
            ("@layer x; @import 'a'; @import 'a';", "1 - yes, 1 - yes"),
            ("@supports (a: b) {} @import 'a';", "1 - unknown"),
            ("@import 'a' {} .a{top:2}", "2 - yes"),
            ("@media all { @import 'a'; }", ""),
            ("@namespace url(x); @import 'a';", ""),
            // A file in itself.
            ("@import 'm'; .a{top:2}", "2 - yes"),
        ] {
            assert_eq!(linked(&[("m", css), a]), want, "{css}");
        }
        // Conditions, layers and files in each other.
        let files = [
            ("m", "@import 'n' layer(o) screen;"),
            ("n", "@import 'a' layer(i); .a{top:2}"),
            a,
        ];
        assert_eq!(linked(&files), "1 0 yes, 2 1 yes");
        // Files that import each other many times come to an end.
        let many = "@import 'n';".repeat(50);
        let all = [
            ("m", many.as_str()),
            ("n", &many.replace('n', "o")),
            ("o", &many.replace('n', "a")),
            a,
        ];
        assert!(linked(&all).matches("1 -").count() < 2200);
    }
}
