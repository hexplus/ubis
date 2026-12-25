//! Who calls a function or uses a component, and with what.

use super::code::*;
use super::flow::*;
use super::lexer::*;
use super::links::*;
use super::roles::*;
use super::*;

/// A place that gives a function its arguments.
#[derive(Clone, Copy, Debug)]
pub(super) struct Site {
    pub file: usize,
    pub kind: SiteKind,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum SiteKind {
    /// The parenthesis.
    Call(usize),
    /// The name of the tag.
    Tag(usize),
    /// `createElement(Button, { … })`: the parenthesis, and whether the
    /// properties are in `props` of the object.
    Create(usize, bool),
    /// `list.map(render)`: the tokens of the list.
    Visit(usize, usize),
}

/// Whoever has a function.
pub(super) enum Holder {
    Name(String),
    Default,
    /// `list.map(…)`: the tokens of the list.
    List(usize, usize),
    /// `<For each={…}>{…}</For>`
    For(Span),
    /// `set((old) => …)`
    Setter(String),
}

/// Called with one element of a list after the other.
const VISITORS: [&str; 9] = [
    "map",
    "flatMap",
    "forEach",
    "filter",
    "find",
    "findLast",
    "some",
    "every",
    "findIndex",
];

/// Calls that make an element of a component: whether they take the properties
/// in `props`.
fn creates(name: &str) -> Option<bool> {
    match name {
        "createElement" | "h" | "jsx" | "jsxs" | "createApp" => Some(false),
        "mount" | "hydrate" | "render" => Some(true),
        _ => None,
    }
}

impl Values<'_> {
    /// What a function is given in one place, by everyone who calls it.
    pub(super) fn given(
        &self,
        ask: &mut Ask,
        file: usize,
        at: usize,
        place: usize,
        path: &[Key],
    ) -> Option<Shape> {
        self.once(ask, file, format!("{at} {place}"), path, |ask| {
            let code = self.code(file)?;
            let t = self.tokens(file, &code);
            let open = code.token_at(at)?;
            let mut shape = Self::nothing(ask);
            if t.text(open) == "(" {
                let list = group(&self.files[file].text, at)?;
                let list = self.split(file, &list[1..list.len() - 1]);
                let own = list.get(place)?;
                let default = top(own)
                    .into_iter()
                    .find(|i| self.is(file, own.get(*i), "="));
                if let Some(i) = default {
                    shape = shape.or(self.value(ask, file, &own[i + 1..], path)?);
                }
            }
            let Some(holder) = self.holder(file, &t, open) else {
                // Given to somebody else, or in an object.
                let first = match (1..=3).find(|n| t.before(open, *n) == "function") {
                    Some(n) => open - n,
                    None if t.before(open, 1) == "async" => open - 1,
                    None => open,
                };
                let whole = self.expression(file, t.all()[first].start)?;
                let last = code.token_at(whole.last()?.start)?;
                let calls = self.calls_of(file, &t, first, last)?;
                return self.by_calls(ask, &calls, place, path, shape);
            };
            match holder {
                Holder::List(from, to) => {
                    let list = &t.all()[from..=to];
                    Some(shape.or(self.visited(ask, file, list, place, path)?))
                }
                Holder::For(list) if place == 0 => {
                    let list = self.filling(file, list)?;
                    let path = [&[Key::Any], path].concat();
                    Some(shape.or(self.plain(ask, file, &list, &path)?))
                }
                Holder::Setter(name) if place == 0 => {
                    let known = self.meaning(file, &name)?;
                    let [Meaning::Part { whole, second, .. }] = &known.meanings[..] else {
                        return None;
                    };
                    let Meaning::Value(at) = **whole else {
                        return None;
                    };
                    // The other name is the setter itself, seen from the value.
                    if *second == Second::Unknown {
                        return None;
                    }
                    let own = Second::Name(name);
                    let path = [&[Key::Name("0".into())], path].concat();
                    Some(shape.or(self.state_value(ask, file, at, &own, &path)?))
                }
                Holder::Name(name) => {
                    let known = self.meaning(file, &name)?;
                    if known.exported.is_empty()
                        && known.meanings.len() == 1
                        && self.sites(file, &name).is_none()
                    {
                        let calls = self.changes(file, &name, &[name_key(CALLED)])?;
                        return self.by_calls(ask, &calls, place, path, shape);
                    }
                    self.by_sites(ask, file, &name, place, path, shape)
                }
                Holder::Default => self.by_sites(ask, file, "default ", place, path, shape),
                _ => None,
            }
        })
    }

    /// The arguments in these calls.
    fn by_calls(
        &self,
        ask: &mut Ask,
        calls: &Changes,
        place: usize,
        path: &[Key],
        mut shape: Shape,
    ) -> Option<Shape> {
        for call in &calls.values {
            let site = Site {
                file: call.file,
                kind: SiteKind::Call(call.at),
            };
            shape = shape.or(self.site_value(ask, site, place, path)?);
        }
        Some(shape)
    }

    /// What `list.map(…)` gives to a function.
    fn visited(
        &self,
        ask: &mut Ask,
        file: usize,
        list: &[Token],
        place: usize,
        path: &[Key],
    ) -> Option<Shape> {
        match place {
            0 => self.plain(ask, file, list, &[&[Key::Any], path].concat()),
            // The place in the list.
            1 if path.is_empty() => Some(WORD),
            _ => None,
        }
    }

    fn by_sites(
        &self,
        ask: &mut Ask,
        file: usize,
        name: &str,
        place: usize,
        path: &[Key],
        mut shape: Shape,
    ) -> Option<Shape> {
        for site in self.sites(file, name)?.iter() {
            shape = shape.or(self.site_value(ask, *site, place, path)?);
        }
        Some(shape)
    }

    /// What the component that this file is gets in its properties.
    pub(super) fn property(&self, ask: &mut Ask, file: usize, path: &[Key]) -> Option<Shape> {
        if path.is_empty() {
            return None;
        }
        self.once(ask, file, "a property".into(), path, |ask| {
            let mut shape = Self::nothing(ask);
            let code = self.code(file)?;
            if code.words("customElement").is_empty() && code.language == Language::Vue {
                shape = shape.or(self.defaults(ask, file, &code, path)?);
            }
            self.by_sites(ask, file, "default ", 0, path, shape)
        })
    }

    /// `withDefaults(…, { tone: "plain" })` and `{ tone: { default: "plain" } }`.
    fn defaults(&self, ask: &mut Ask, file: usize, code: &File, path: &[Key]) -> Option<Shape> {
        let src = &self.files[file].text;
        let t = self.tokens(file, code);
        let mut shape = Self::nothing(ask);
        for name in ["defineProps", "withDefaults"] {
            for &at in code.words(name) {
                let Some(i) = code.token_at(at) else { continue };
                let open = match t.text(i + 1) {
                    "<" => t.after_generics(i + 1)?,
                    _ => i + 1,
                };
                if t.text(open) != "(" {
                    if t.before(i, 1) == "{" || t.before(i, 1) == "," {
                        continue; // imported
                    }
                    return None;
                }
                let args = group(src, t.all()[open].start)?;
                let args = self.split(file, &args[1..args.len() - 1]);
                let arg = if name == "defineProps" {
                    args.first()
                } else {
                    args.get(1)
                };
                let Some(arg) = arg else { continue };
                if self.is(file, arg.first(), "[") {
                    continue; // only names
                }
                if name == "withDefaults" {
                    shape = shape.or(self.value(ask, file, arg, path)?);
                    continue;
                }
                // `{ tone: String }` or `{ tone: { type: String, default: … } }`
                if !self.is(file, arg.first(), "{") {
                    return None;
                }
                for part in self.split(file, &arg[1..arg.len() - 1]) {
                    let [first, colon, value @ ..] = part else {
                        return None;
                    };
                    if !self.is(file, Some(colon), ":") {
                        return None;
                    }
                    let own = match (key(src, first)?, &path[0]) {
                        (Key::Name(a), Key::Name(b)) => a == *b,
                        _ => true,
                    };
                    if own && self.is(file, value.first(), "{") {
                        let path = [&[Key::Name("default".into())], &path[1..]].concat();
                        shape = shape.or(self.value(ask, file, value, &path)?);
                    }
                }
            }
        }
        Some(shape)
    }

    /// Who has the function whose parameters start at this token.
    pub(super) fn holder(&self, file: usize, t: &Tokens, open: usize) -> Option<Holder> {
        let mut first = open;
        let named = t.before(open, 2) == "function" || t.before(open, 1) == ">";
        if t.before(open, 1) == "function" || named {
            // `function name<T>(…)`, `function (…)`
            let word = (open.saturating_sub(60)..open)
                .rev()
                .find(|i| t.text(*i) == "function")?;
            first = word;
            let own = t.text(word + 1);
            let has_name = t.kind(word + 1) == Some(Kind::Word);
            if t.before(first, 1) == "async" {
                first -= 1;
            }
            let before = t.before(first, 1);
            let statement = matches!(before, "" | ";" | "{" | "}" | "export" | ")")
                || (t.all()[first].line
                    && first > 0
                    && matches!(
                        t.kind(first - 1),
                        Some(Kind::Word | Kind::Text | Kind::Close)
                    )
                    && !matches!(before, "return" | "default"));
            if statement
                && has_name
                && !matches!(t.kind(first.wrapping_sub(1)), Some(Kind::Text) if !t.all()[first].line)
            {
                return Some(Holder::Name(own.to_string()));
            }
            if before == "default" && t.before(first, 2) == "export" {
                return Some(match has_name {
                    true => Holder::Name(own.to_string()),
                    false => Holder::Default,
                });
            }
            // It could call itself by its name.
            if has_name && self.files_words(file, own) > 1 {
                return match self.held(file, t, first, 0)? {
                    Holder::Name(name) if name == own => Some(Holder::Name(name)),
                    _ => None,
                };
            }
        } else if t.before(open, 1) == "async" {
            first -= 1;
        }
        self.held(file, t, first, 0)
    }

    fn files_words(&self, file: usize, name: &str) -> usize {
        self.code(file).map_or(0, |c| c.words(name).len())
    }

    /// Who has what an expression gives that starts at this token.
    fn held(&self, file: usize, t: &Tokens, first: usize, depth: usize) -> Option<Holder> {
        if depth > 4 {
            return None;
        }
        match t.before(first, 1) {
            "=" => {
                let k = first.checked_sub(2)?;
                let own = t.kind(k) == Some(Kind::Word)
                    && matches!(t.role(k), Role::Declared { .. } | Role::Assigned(_));
                if own {
                    return Some(Holder::Name(t.text(k).to_string()));
                }
                // `const Button: FC<Props> = …`
                let around = t.file.around(first);
                let word = (first.saturating_sub(80)..first).rev().find(|i| {
                    t.file.around(*i) == around
                        && matches!(t.text(*i), "const" | "let" | "var" | ";")
                })?;
                match t.role(word + 1) {
                    Role::Declared {
                        meaning: Meaning::Value(at),
                        ..
                    } if at == t.all()[first].start => {
                        Some(Holder::Name(t.text(word + 1).to_string()))
                    }
                    _ => None,
                }
            }
            "default" if t.before(first, 2) == "export" => Some(Holder::Default),
            "(" => {
                let call = first - 1;
                let name = t.callee(call)?;
                let text = t.text(name);
                if t.before(name, 1) == "." && t.before(name, 2) != "React" {
                    if !VISITORS.contains(&text) {
                        return None;
                    }
                    let end = name.checked_sub(2)?;
                    return Some(Holder::List(self.start_of(t, end)?, end));
                }
                let start = if t.before(name, 1) == "." {
                    name - 2
                } else {
                    name
                };
                if WRAPS.contains(&text) && self.outsider(file, text) {
                    return self.held(file, t, start, depth + 1);
                }
                let known = self.meaning(file, text)?;
                let setter = matches!(&known.meanings[..], [Meaning::Part { whole, steps, .. }]
                    if matches!(**whole, Meaning::Value(at) if self.state(file, at).is_some())
                        && matches!(&steps[..], [Step::Key(Key::Name(k), None)] if k == "1"));
                setter.then(|| Holder::Setter(text.to_string()))
            }
            "{" => {
                // `<For each={list}>{(item) => …}</For>`
                let src = t.src;
                let at = t.all()[first - 1].start;
                let before = src[..at].trim_end();
                let tag = before.rfind("<For").filter(|p| at - p < 2000)?;
                let tag = attributes(src, tag + 1)?;
                let own = tag.name.of(src) == "For"
                    && tag.end == before.len()
                    && self.outsider(file, "For");
                let each = tag.attrs.iter().find(|a| a.name.of(src) == "each")?;
                match each.value {
                    Given::Code(code) if own => Some(Holder::For(code)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The first token of `a.b(c)[d]` by its last.
    fn start_of(&self, t: &Tokens, end: usize) -> Option<usize> {
        let mut i = end;
        for _ in 0..40 {
            if t.text(i) == "!" {
                i = i.checked_sub(1)?;
            }
            if t.kind(i)? == Kind::Close {
                i = t.open_of(i)?;
                let called = i.checked_sub(1).is_some_and(|p| {
                    (t.kind(p) == Some(Kind::Word) && !UNFINISHED.contains(&t.text(p)))
                        || t.kind(p) == Some(Kind::Close)
                });
                if called && !t.all()[i].line {
                    i -= 1;
                    continue;
                }
            } else if !matches!(t.kind(i)?, Kind::Word | Kind::Text) {
                return None;
            }
            if matches!(t.before(i, 1), "." | "?.") {
                i = i.checked_sub(2)?;
                continue;
            }
            return (t.before(i, 1) != "new").then_some(i);
        }
        None
    }

    // -----------------------------------------------------------------------
    // Everyone who calls a function
    // -----------------------------------------------------------------------

    /// `default ` is what a file exports without a name.
    pub(super) fn sites(&self, file: usize, name: &str) -> Option<Rc<Vec<Site>>> {
        let key = (file, name.to_string());
        if let Some(known) = self.sites.borrow().get(&key) {
            return known.clone();
        }
        let new = self.find_sites(file, name).map(Rc::new);
        self.sites.borrow_mut().insert(key, new.clone());
        new
    }

    fn find_sites(&self, file: usize, name: &str) -> Option<Vec<Site>> {
        let mut out = Vec::new();
        let mut seen: HashSet<(usize, String, bool)> = HashSet::new();
        // File, name, and whether it is the name that other files see.
        let mut open: Vec<(usize, String, bool)> = match name {
            "default " => vec![(file, "default".into(), true)],
            _ => vec![(file, name.into(), false)],
        };
        let mut exported: Option<usize> = None;
        while let Some(next) = open.pop() {
            if !seen.insert(next.clone()) {
                continue;
            }
            if seen.len() > 200 {
                return None;
            }
            let (f, name, outside) = next;
            if !outside {
                let known = self.uses(f, &name, &mut out, &mut open)?;
                open.extend(known.exported.iter().map(|e| (f, e.clone(), true)));
                if !self.code(f)?.module {
                    // Scripts on one page share their names.
                    for g in self.strangers(f, &name) {
                        self.uses(g, &name, &mut out, &mut open)?;
                    }
                }
                continue;
            }
            exported = exported.or(Some(f));
            if self.is_route(f) {
                return None;
            }
            for link in self.importers(f, &name)? {
                match &link.taken {
                    Taken::Names(names) => {
                        let ours = names.iter().filter(|n| n.0 == name);
                        open.extend(ours.map(|n| (link.file, n.1.clone(), false)));
                    }
                    Taken::Passed(names) => {
                        let ours = names.iter().filter(|n| n.0 == name);
                        open.extend(ours.map(|n| (link.file, n.1.clone(), true)));
                    }
                    Taken::All if name != "default" => {
                        open.push((link.file, name.clone(), true));
                    }
                    Taken::Later(own) if name == "default" => {
                        open.push((link.file, own.clone(), false));
                    }
                    Taken::All | Taken::Later(_) => {}
                    Taken::Space(space) => {
                        self.space_uses(link.file, space, &name, &mut out, &mut open)?;
                    }
                    Taken::Unknown => return None,
                }
            }
            if name == "default" {
                self.by_file_name(f, &mut out)?;
            } else {
                for g in self.strangers(f, &name) {
                    self.uses(g, &name, &mut out, &mut open)?;
                }
            }
        }
        // Something that nobody uses is called by a framework.
        if let Some(f) = exported
            && !out.iter().any(|s| s.file != f)
        {
            return None;
        }
        // These give properties to elements that others made.
        let changes = ["cloneElement", "cloneVNode", "$set"];
        if out.iter().any(|s| !matches!(s.kind, SiteKind::Call(_)))
            && changes.iter().any(|c| !self.with_word(c).is_empty())
        {
            return None;
        }
        Some(out)
    }

    /// Files that a framework loads by where they are.
    fn is_route(&self, file: usize) -> bool {
        let path = self.files[file].path.replace('\\', "/");
        let mut parts = path.split('/').rev();
        let name = parts.next().unwrap_or("");
        let stem = name.split('.').next().unwrap_or("");
        let special = [
            "page",
            "layout",
            "template",
            "error",
            "loading",
            "not-found",
            "default",
            "global-error",
            "route",
            "_app",
            "_document",
            "_error",
            "_layout",
            "root",
        ];
        name.starts_with('+')
            || name.starts_with('[')
            || special.contains(&stem)
            || parts.any(|p| ["pages", "routes", "layouts"].contains(&p))
    }

    /// Everything that is done with a name in a file.
    fn uses(
        &self,
        file: usize,
        name: &str,
        out: &mut Vec<Site>,
        open: &mut Vec<(usize, String, bool)>,
    ) -> Option<Rc<Name>> {
        let known = self.meaning(file, name)?;
        let code = self.code(file)?;
        let t = self.tokens(file, &code);
        let mut site = |kind| out.push(Site { file, kind });
        for &i in &known.used {
            let (before, after) = (t.before(i, 1), t.text(i + 1));
            let start = |i: usize| t.all()[i].start;
            if before == "<" && t.all()[i].start == t.all()[i - 1].end && after != "." {
                site(SiteKind::Tag(start(i)));
                continue;
            }
            if before == "/" && t.before(i, 2) == "<" {
                continue; // the end of it
            }
            if after == "(" && before != "new" {
                site(SiteKind::Call(start(i + 1)));
                continue;
            }
            if after == "=" && t.kind(i) == Some(Kind::Word) && before != "." {
                continue; // another value, whose uses are the same
            }
            if before == "typeof" {
                continue;
            }
            if after == "." && ["displayName", "propTypes", "name"].contains(&t.text(i + 2)) {
                continue;
            }
            let around = code.around(i);
            // `components: { Button }` in Vue.
            if code.language == Language::Vue
                && around.is_some_and(|o| t.text(o) == "{" && t.before(o, 2) == "components")
            {
                continue;
            }
            let first = around.filter(|o| *o + 1 == i && t.text(*o) == "(")?;
            let callee = t.callee(first)?;
            let text = t.text(callee);
            let own = t.before(callee, 1) != "." || t.before(callee, 2) == "React";
            if !own && VISITORS.contains(&text) && after == ")" {
                let end = callee.checked_sub(2)?;
                site(SiteKind::Visit(self.start_of(&t, end)?, end));
                continue;
            }
            let begin = if t.before(callee, 1) == "." {
                callee - 2
            } else {
                callee
            };
            if own && WRAPS.contains(&text) && self.outsider(file, text) {
                match self.held(file, &t, begin, 0)? {
                    Holder::Name(n) => open.push((file, n, false)),
                    Holder::Default => open.push((file, "default".into(), true)),
                    _ => return None,
                }
                continue;
            }
            match creates(text) {
                Some(inside) if own && self.outsider(file, text) => {
                    site(SiteKind::Create(start(first), inside));
                }
                _ => return None,
            }
        }
        for tag in &code.tags {
            let text = tag.name.of(t.src);
            let same = match code.language {
                Language::Vue => pascal(text) == pascal(name),
                _ => text == name,
            };
            if same {
                site(SiteKind::Tag(tag.name.start));
            } else if text.strip_prefix(name).is_some_and(|r| r.starts_with('.')) {
                return None;
            }
        }
        Some(known)
    }

    /// `import * as ui`, and then `ui.Button`.
    fn space_uses(
        &self,
        file: usize,
        space: &str,
        name: &str,
        out: &mut Vec<Site>,
        open: &mut Vec<(usize, String, bool)>,
    ) -> Option<()> {
        let known = self.meaning(file, space)?;
        let code = self.code(file)?;
        let t = self.tokens(file, &code);
        if !known.exported.is_empty() {
            return None;
        }
        for &i in &known.used {
            if t.text(i + 1) != "." || t.kind(i + 2)? != Kind::Word {
                // `const { Button } = ui`
                let names = self.taken_out(&t, i, name)?;
                open.extend(names.into_iter().map(|n| (file, n, false)));
                continue;
            }
            if t.text(i + 2) != name {
                continue;
            }
            let kind = match (t.before(i, 1), t.text(i + 3)) {
                ("/", _) if t.before(i, 2) == "<" => continue,
                ("<", _) => SiteKind::Tag(t.all()[i].start),
                (_, "(") => SiteKind::Call(t.all()[i + 3].start),
                _ => return None,
            };
            out.push(Site { file, kind });
        }
        for tag in &code.tags {
            if tag.name.of(t.src) == format!("{space}.{name}") {
                let kind = SiteKind::Tag(tag.name.start);
                out.push(Site { file, kind });
            }
        }
        Some(())
    }

    /// `const { name, other: b } = space`: what `name` is called here.
    fn taken_out(&self, t: &Tokens, space: usize, name: &str) -> Option<Vec<String>> {
        let close = space.checked_sub(2)?;
        if t.before(space, 1) != "=" || t.text(close) != "}" {
            return None;
        }
        let open = t.open_of(close)?;
        if !matches!(t.before(open, 1), "const" | "let" | "var") {
            return None;
        }
        let mut out = Vec::new();
        for i in (open + 1..close).filter(|i| t.kind(*i) == Some(Kind::Word)) {
            match t.role(i) {
                Role::Declared {
                    meaning: Meaning::Part { steps, .. },
                    ..
                } => match &steps[..] {
                    [Step::Key(Key::Name(k), _)] if k == name => out.push(t.text(i).into()),
                    [Step::Key(Key::Name(_), _)] => {}
                    _ => return None,
                },
                Role::Other => {}
                _ => return None,
            }
        }
        Some(out)
    }

    /// Vue finds components by the names of their files, too.
    fn by_file_name(&self, file: usize, out: &mut Vec<Site>) -> Option<()> {
        let path = self.files[file].path.replace('\\', "/");
        let Some(stem) = path.strip_suffix(".vue") else {
            // Markdown can name its layout.
            let name = path.rsplit('/').next().unwrap_or("");
            let named = |f: &Source| f.path.ends_with(".md") && f.text.contains(name);
            let astro = path.ends_with(".astro");
            return (!astro || !self.files.iter().any(named)).then_some(());
        };
        let mut parts = stem.rsplit('/');
        let mut stem = parts.next().unwrap_or("");
        if stem == "index" {
            stem = parts.next().unwrap_or("");
        }
        let own = pascal(stem);
        for (f, other) in self.files.iter().enumerate() {
            if !(other.path.ends_with(".vue") || self.may_run(f) && language(other).is_none()) {
                continue;
            }
            let Some(code) = self.code(f) else {
                // Something else that may well use it.
                if other.text.contains(stem) {
                    return None;
                }
                continue;
            };
            if code.broken {
                return None;
            }
            let src = other.text.as_str();
            for tag in &code.tags {
                let text = tag.name.of(src);
                let name = pascal(text);
                let ours = name.ends_with(&own) && name.starts_with(|c: char| c.is_uppercase());
                let imported = || {
                    let name = self.imported_as(f, text);
                    self.meaning(f, &name)
                        .is_none_or(|k| !k.meanings.is_empty())
                };
                let html = text == text.to_lowercase() && !text.contains('-');
                if ours && !html && !imported() {
                    let kind = SiteKind::Tag(tag.name.start);
                    out.push(Site { file: f, kind });
                }
            }
            // `<component is="Button">`
            let quoted =
                |t: &Token| t.kind == Kind::Text && pascal(&src[t.start + 1..t.end - 1]) == own;
            let named = |tag: &Used| {
                let tag = attributes(src, tag.name.start);
                let attrs = tag.map_or(Vec::new(), |t| t.attrs);
                attrs.iter().any(|a| match a.value {
                    Given::Text(v) => a.name.of(src) == "is" && pascal(v.of(src)) == own,
                    _ => false,
                })
            };
            if code.tokens.iter().any(quoted) || code.tags.iter().any(named) {
                return None;
            }
        }
        Some(())
    }

    /// The name in the scripts of a file for a tag, as in `<my-button>`.
    pub(super) fn imported_as(&self, file: usize, tag: &str) -> String {
        let known = |name: &String| {
            self.meaning(file, name)
                .is_some_and(|k| !k.meanings.is_empty())
        };
        let names = [tag.to_string(), pascal(tag), camel(tag)];
        names.iter().find(|n| known(n)).unwrap_or(&names[0]).clone()
    }

    /// What one of them gives.
    fn site_value(&self, ask: &mut Ask, site: Site, place: usize, path: &[Key]) -> Option<Shape> {
        let file = site.file;
        let src = &self.files[file].text;
        match site.kind {
            SiteKind::Call(open) => {
                let call = group(src, open)?;
                let args = self.split(file, &call[1..call.len() - 1]);
                if args.iter().any(|a| self.is(file, a.first(), "...")) {
                    return None;
                }
                match args.get(place) {
                    Some(a) => self.plain(ask, file, a, path),
                    None => Some(Self::nothing(ask)),
                }
            }
            SiteKind::Create(open, inside) => {
                let call = group(src, open)?;
                let args = self.split(file, &call[1..call.len() - 1]);
                if place != 0 || matches!(path.first(), Some(Key::Name(k)) if k == "children") {
                    return None;
                }
                let Some(props) = args.get(1) else {
                    return Some(Self::nothing(ask));
                };
                if self.is(file, props.first(), "...") {
                    return None;
                }
                match inside {
                    true => {
                        let path = [&[Key::Name("props".into())], path].concat();
                        self.plain(ask, file, props, &path)
                    }
                    false => self.plain(ask, file, props, path),
                }
            }
            SiteKind::Visit(from, to) => {
                let code = self.code(file)?;
                self.visited(ask, file, &code.tokens[from..=to], place, path)
            }
            SiteKind::Tag(name) => {
                if place != 0 {
                    return None;
                }
                self.of_tag(ask, file, name, path)
            }
        }
    }

    /// An attribute of a tag.
    fn of_tag(&self, ask: &mut Ask, file: usize, name: usize, path: &[Key]) -> Option<Shape> {
        let src = &self.files[file].text;
        let tag = attributes(src, name)?;
        let (first, rest) = path.split_first()?;
        let language = self.code(file)?.language;
        let vue = language == Language::Vue;
        let Key::Name(wanted) = first else {
            return None;
        };
        let mut shape = Self::nothing(ask);
        let children = match language {
            Language::Vue => false,
            _ => wanted == "children" || wanted == "$$slots",
        };
        if (children && !tag.closed) || matches!(wanted.as_str(), "ref" | "$attrs" | "$slots") {
            return None;
        }
        for a in &tag.attrs {
            let full = a.name.of(src);
            if full.is_empty() {
                let Given::Code(code) = a.value else {
                    return None;
                };
                let tokens = self.filling(file, code);
                let text = code.of(src).trim();
                if text.starts_with("...") {
                    let at = code.end - code.of(src).trim_start().len() + 3;
                    let tokens = self.filling(file, Span::new(at, code.end))?;
                    shape = shape.or(self.plain(ask, file, &tokens, path)?);
                } else if text.starts_with("/*") && text.ends_with("*/") {
                } else if text == wanted {
                    shape = shape.or(self.plain(ask, file, &tokens?, rest)?);
                } else if !text.chars().all(word_char) {
                    return None;
                }
                continue;
            }
            let mut attr = full;
            let mut bound = false;
            if vue {
                if attr == "v-bind" {
                    let Given::Text(code) = a.value else {
                        return None;
                    };
                    // Any spelling of the name could be in it.
                    let tokens = self.filling(file, code)?;
                    shape = shape.or(self.plain(ask, file, &tokens, path)?);
                    if kebab(wanted) != *wanted {
                        let path = [&[Key::Name(kebab(wanted))], rest].concat();
                        shape = shape.or(self.plain(ask, file, &tokens, &path)?);
                    }
                    continue;
                }
                if let Some(model) = attr.strip_prefix("v-model") {
                    let model = model.trim_start_matches(':').split('.').next()?;
                    let model = if model.is_empty() {
                        "modelValue"
                    } else {
                        model
                    };
                    if camel(model) == *wanted {
                        return None;
                    }
                    continue;
                }
                let short = attr.strip_prefix("v-bind:").or(attr.strip_prefix(':'));
                if let Some(short) = short {
                    if short.starts_with('[') {
                        return None;
                    }
                    attr = short.split('.').next()?;
                    bound = true;
                }
            } else if language == Language::Svelte {
                attr = attr.strip_prefix("bind:").unwrap_or(attr);
            }
            let same = match vue {
                true => camel(attr) == camel(wanted),
                false => attr == wanted,
            };
            if !same {
                continue;
            }
            shape = shape.or(match a.value {
                Given::Nothing if bound || attr != full => {
                    // `:tone`, `bind:tone`
                    self.name(ask, file, &camel(attr), rest)?
                }
                Given::Nothing => Self::nothing(ask),
                Given::Text(code) if bound => {
                    let tokens = self.filling(file, code)?;
                    self.plain(ask, file, &tokens, rest)?
                }
                Given::Text(_) if !rest.is_empty() => return None,
                Given::Text(text) if language == Language::Svelte => self.mixed(ask, file, text)?,
                Given::Text(text) if text.of(src).contains('&') => return None,
                Given::Text(text) => self.string(ask, file, text)?,
                Given::Code(code) => {
                    let tokens = self.filling(file, code)?;
                    self.plain(ask, file, &tokens, rest)?
                }
                Given::Template(text) => {
                    let whole = Span::new(text.start - 1, text.end + 1);
                    let tokens = self.filling(file, whole)?;
                    self.plain(ask, file, &tokens, rest)?
                }
            });
        }
        Some(shape)
    }

    /// The tags in the markup of a file, each of them once.
    pub fn tags(&self, file: usize) -> BTreeSet<&str> {
        let src = self.files[file].text.as_str();
        let code = self.code(file);
        code.map_or(BTreeSet::new(), |c| {
            c.tags.iter().map(|t| t.name.of(src)).collect()
        })
    }

    /// Does the script of a file have something of this name for a tag?
    pub fn is_component(&self, file: usize, tag: &str) -> bool {
        let known = self.meaning(file, &self.imported_as(file, tag));
        known.is_some_and(|k| !k.meanings.is_empty())
    }

    /// Files that a component in the markup of `file` can come from.
    pub fn components(&self, file: usize, tag: &str) -> Vec<usize> {
        if let Some(Taker::Component(f)) = self.taker(file, &self.imported_as(file, tag), 0) {
            return vec![f];
        }
        let own = pascal(tag);
        let stems = self.stems.get_or_init(|| {
            let mut out = Vec::new();
            for (i, f) in self.files.iter().enumerate() {
                let path = f.path.replace('\\', "/");
                let Some(path) = path.strip_suffix(".vue") else {
                    continue;
                };
                let mut parts = path.rsplit('/').filter(|p| *p != "index");
                out.extend(parts.next().map(|p| (pascal(p), i)));
            }
            out
        });
        let ours = stems.iter().filter(|s| own.ends_with(&s.0));
        ours.map(|s| s.1).collect()
    }
}

/// `my-button` and `myButton` are `MyButton`.
fn pascal(name: &str) -> String {
    let name = camel(name);
    let mut letters = name.chars();
    match letters.next() {
        Some(c) => c.to_uppercase().chain(letters).collect(),
        None => name,
    }
}

/// `myName` is `my-name`.
fn kebab(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() {
            out.push('-');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}
