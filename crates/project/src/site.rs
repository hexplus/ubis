//! Checks for any project: its stylesheets, the styles in its components, and
//! the classes in its markup. Nothing here needs a configuration or a recipe.

use crate::discover::Found;
use crate::modules::{self, ENDING};
use crate::{Config, Settings, files};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use ubis_analysis::check::{analyze_linked, syntax};
use ubis_analysis::effects::{Effects, Shadow};
use ubis_analysis::imports::{Linked, link};
use ubis_analysis::ir::{Ir, build_each};
use ubis_analysis::suppress::apply;
use ubis_analysis::{Diagnostic, Label, Severity, Source, support, validity};
use ubis_cascade::precedence::Criterion;
use ubis_compiler::compile;
use ubis_markup::{Class, classes, embedded, scan, script};
use ubis_syntax::{Span, parse};

pub struct Site {
    /// Whatever the findings are about. A file can be here more than once.
    pub sources: Vec<Source>,
    pub diagnostics: Vec<Diagnostic>,
    pub ignored: usize,
    /// How many of each were read.
    pub stylesheets: usize,
    pub markup: usize,
    /// What was not read, by reason.
    pub skipped: BTreeMap<String, usize>,
}

/// `config` says how findings count, and how recipes compile.
pub fn check(found: Found, config: &Config) -> Result<Site, String> {
    check_with(found, config, &|_| None)
}

/// Other contents of a file, by path. `Some(None)` if there is no such file.
pub(crate) type Texts<'a> = dyn Fn(&str) -> Option<Option<String>> + 'a;

/// As if these files had other contents.
pub(crate) fn check_with(mut found: Found, config: &Config, texts: &Texts) -> Result<Site, String> {
    for s in found.css.iter_mut().chain(&mut found.markup) {
        if let Some(Some(text)) = texts(&s.path) {
            s.text = text;
        }
    }
    let Found {
        css,
        extended,
        mut markup,
        mut skipped,
    } = found;
    let mut site = Site {
        sources: Vec::new(),
        diagnostics: Vec::new(),
        ignored: 0,
        stylesheets: css.len() + extended.len(),
        markup: markup.len(),
        skipped: BTreeMap::new(),
    };

    // Styles in a component become a stylesheet in which everything else is
    // blank, so that each place stays the same. In the markup they are blank,
    // so that a comment counts once.
    let mut roots = css;
    let plain = roots.len();
    let mut whole: Vec<(usize, String)> = Vec::new();
    let mut inline: Vec<Vec<Span>> = Vec::new();
    for (i, file) in markup.iter_mut().enumerate() {
        if script(file) {
            inline.push(Vec::new());
            continue;
        }
        let e = embedded(&file.text);
        if e.other > 0 {
            let why = "`<style>` or `style` in another language";
            *skipped.entry(why.into()).or_default() += e.other;
        }
        for &span in &e.sheets {
            roots.push(Source {
                path: file.path.clone(),
                text: only(&file.text, &[span], ""),
            });
        }
        if !e.sheets.is_empty() {
            let rest = without(&file.text, &e.sheets);
            whole.push((i, std::mem::replace(&mut file.text, rest)));
        }
        inline.push(e.inline);
    }
    let parts = plain..roots.len();

    let mut linked = link(roots, &|from: &str, url: &str| {
        files::imported_or(from, url, texts)
    });
    linked.only_imported(&|_| true);
    let mut more = modules::composed(&linked);
    for (i, sheet) in linked.sheets.iter().enumerate() {
        let text = &linked.sources[i].text;
        support::check(i, text, sheet, config.browsers, &mut more);
    }
    let report = analyze_linked(&linked, &config.severity, more);
    site.ignored += report.ignored;
    site.diagnostics = report.diagnostics;
    let tools = Tools::new(&linked, &markup, &extended, texts);
    if tools.inputs > 0 {
        let why = "written for another tool, such as Tailwind: check also what it makes of it";
        skipped.insert(why.into(), tools.inputs);
    }
    site.diagnostics
        .retain(|d| !tools.explain(d, &linked.sources));

    let first = linked.sources.len();
    let mut found = Vec::new();
    for (i, spans) in inline.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
        // `style="top: 0"` is `*{top: 0}` in the same place.
        let text = only(&markup[i].text, spans, "*{}");
        let sheet = parse(&text);
        syntax(first + i, &sheet, &mut found);
        validity::check(first + i, &text, &sheet, &[], &mut found);
        support::check(first + i, &text, &sheet, config.browsers, &mut found);
    }
    modules::used(&linked, &markup, first, &mut found);
    let irs = build_each(&linked);
    let styles = Styles::new(&linked, &irs, &parts);
    let toggled = toggled(&markup);
    let numbered: Vec<_> = markup.iter().enumerate().collect();
    let each = files::each(&numbered, |(i, file)| {
        without_effect(first + i, file, &styles, &toggled)
    });
    found.extend(each.into_iter().flatten());

    let mut recipes = Vec::new();
    let mut complete = true;
    if !extended.is_empty() {
        let c = Config {
            input: extended,
            ..config.clone()
        };
        let s = Settings::resolve(c, Path::new("."), &|p| texts(&files::display(p)).flatten())?;
        let c = compile(&s.sources, &s.options);
        // Without output nothing is said about markup.
        complete = c.artifacts.is_some();
        if complete {
            found.extend(s.judge_markup(&c, &markup, first)?);
        }
        let after = first + markup.len();
        for mut d in c.diagnostics {
            d.labels.iter_mut().for_each(|l| l.source += after);
            site.diagnostics.push(d);
        }
        site.ignored += c.ignored;
        recipes = s.sources;
    }
    site.ignored += apply(
        &mut found,
        &markup,
        first,
        &config.severity,
        false,
        complete,
    );
    site.diagnostics.extend(found);

    for (i, text) in whole {
        markup[i].text = text;
    }
    // Also in the stylesheets that were made from them.
    let texts: HashMap<&str, &str> = markup.iter().map(|m| (&*m.path, &*m.text)).collect();
    for s in &mut linked.sources[parts] {
        if let Some(text) = texts.get(&*s.path) {
            s.text = (*text).to_string();
        }
    }
    site.sources = linked.sources;
    site.sources.extend(markup);
    site.sources.extend(recipes);
    site.skipped = skipped;
    let sources = &site.sources;
    // What is excluded is read all the same: others can use what it defines.
    let excluded = config.excluded();
    site.diagnostics.retain_mut(|d| {
        let out = |l: &Label| excluded(&sources[l.source].path);
        let n = d.places().filter(|l| out(l)).count();
        site.ignored += n;
        n == 0 || d.keep(&mut |l| !out(l))
    });
    site.diagnostics.sort_by(|a, b| {
        let key = |d: &Diagnostic| (std::cmp::Reverse(d.severity), d.labels[0].span.start);
        let path = |d: &Diagnostic| &sources[d.labels[0].source].path;
        (key(a).0, path(a), key(a).1).cmp(&(key(b).0, path(b), key(b).1))
    });
    Ok(site)
}

/// `src` with everything blank but these parts. `around` is what is written
/// before a part, and one character after it.
pub(crate) fn only(src: &str, spans: &[Span], around: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for s in spans {
        blank(&src[at..s.start], &mut out);
        at = s.end;
        if let Some(open) = around.get(..around.len().saturating_sub(1))
            && !open.is_empty()
        {
            // An attribute has at least `="` before it, and a quote after it.
            out.truncate(out.len() - open.len());
            out.push_str(open);
            out.push_str(s.of(src));
            out.push_str(&around[open.len()..]);
            at += 1;
        } else {
            out.push_str(s.of(src));
        }
    }
    blank(&src[at..], &mut out);
    out
}

/// `src` with these parts blank.
pub(crate) fn without(src: &str, spans: &[Span]) -> String {
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for s in spans {
        out.push_str(&src[at..s.start]);
        blank(s.of(src), &mut out);
        at = s.end;
    }
    out.push_str(&src[at..]);
    out
}

/// Spaces, as many as there are bytes. Lines stay.
fn blank(text: &str, out: &mut String) {
    out.extend(text.bytes().map(|b| match b {
        b'\n' | b'\r' => b as char,
        _ => ' ',
    }));
}

/// The stylesheets of the project, each as if a page loaded only this one.
struct Styles<'a> {
    effects: Vec<Effects<'a>>,
    /// Which of them have a selector with this class. Those for all markup.
    by_class: HashMap<String, Vec<usize>>,
    /// Those with selectors for parts of a class.
    patterns: Vec<usize>,
    /// Those in a component, which are for this one alone.
    own: HashMap<&'a str, Vec<usize>>,
    /// What those for all markup say about a class with these others. The same
    /// classes are written many times in a project.
    said: RwLock<HashMap<String, Said>>,
}

/// What stylesheets say about a class.
#[derive(Clone)]
enum Said {
    /// None of them has it.
    Nothing,
    /// It does something, or that cannot be excluded.
    Matters,
    /// All that have it say that it does nothing. The first of them says why.
    Useless(usize, Arc<Shadow>),
}

impl<'a> Styles<'a> {
    fn new(linked: &'a Linked, irs: &'a [Ir], parts: &Range<usize>) -> Styles<'a> {
        let mut out = Styles {
            effects: irs.iter().map(Effects::new).collect(),
            by_class: HashMap::new(),
            patterns: Vec::new(),
            own: HashMap::new(),
            said: RwLock::default(),
        };
        for (i, &root) in linked.roots.iter().enumerate() {
            let path = &linked.sources[root].path;
            if parts.contains(&root) {
                out.own.entry(path).or_default().push(i);
            } else if !path.ends_with(ENDING) {
                // The classes of CSS Modules have other names in a page.
                let e = &out.effects[i];
                if e.has_patterns() {
                    out.patterns.push(i);
                }
                for class in e.classes() {
                    let list = out.by_class.entry(class.to_string()).or_default();
                    if list.last() != Some(&i) {
                        list.push(i);
                    }
                }
            }
        }
        out
    }

    /// What `class` does nothing for, with the stylesheet that says so, if no
    /// stylesheet for this file says otherwise.
    fn shadow(&self, path: &str, class: &str, others: &[&str]) -> Option<(usize, Arc<Shadow>)> {
        let own = match self.own.get(path) {
            Some(own) => self.ask(own, own, class, others),
            None => Said::Nothing,
        };
        if matches!(own, Said::Matters) {
            return None;
        }
        // No class has a space in it.
        let key = format!("{class} {}", others.join(" "));
        let known = self
            .said
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned();
        let shared = known.unwrap_or_else(|| {
            let list = self.by_class.get(class).map_or(&[][..], Vec::as_slice);
            let said = self.ask(&self.patterns, list, class, others);
            let mut all = self.said.write().unwrap_or_else(PoisonError::into_inner);
            all.insert(key, said.clone());
            said
        });
        match (shared, own) {
            (Said::Matters, _) => None,
            (Said::Useless(i, s), _) | (_, Said::Useless(i, s)) => Some((i, s)),
            _ => None,
        }
    }

    fn ask(&self, patterns: &[usize], list: &[usize], class: &str, others: &[&str]) -> Said {
        if patterns.iter().any(|i| self.effects[*i].matched(class)) {
            return Said::Matters;
        }
        let mut out = Said::Nothing;
        for &i in list.iter().filter(|i| self.effects[**i].knows(class)) {
            match self.effects[i].shadow(class, others) {
                None => return Said::Matters,
                Some(s) if matches!(out, Said::Nothing) => out = Said::Useless(i, Arc::new(s)),
                Some(_) => {}
            }
        }
        out
    }
}

/// What other tools replace before a browser sees the CSS.
struct Tools {
    /// Stylesheets with such at-rules.
    inputs: usize,
    /// Custom properties that scripts, markup or these tools know.
    names: HashSet<String>,
}

const AT_RULES: [&str; 19] = [
    "tailwind",
    "apply",
    "theme",
    "utility",
    "variant",
    "custom-variant",
    "source",
    "plugin",
    "config",
    "reference",
    "screen",
    "responsive",
    "variants",
    "unocss",
    "value",
    "custom-media",
    "custom-selector",
    "define-mixin",
    "mixin",
];
const FUNCTIONS: [&str; 4] = ["theme", "screen", "v-bind", "token"];
/// In components and CSS Modules.
const PSEUDOS: [&str; 8] = [
    "global",
    "local",
    "deep",
    "slotted",
    "v-deep",
    "v-slotted",
    "v-global",
    "ng-deep",
];
const PROPERTIES: [&str; 2] = ["composes", "compose-with"];

impl Tools {
    fn new(linked: &Linked, markup: &[Source], extended: &[PathBuf], texts: &Texts) -> Tools {
        let mut names = HashSet::new();
        for s in markup {
            custom_names(&s.text, &mut names);
        }
        let read = |p: &PathBuf| match texts(&files::display(p)) {
            Some(text) => text,
            None => files::read(p).ok(),
        };
        for text in extended.iter().filter_map(read) {
            custom_names(&text, &mut names);
        }
        let mut inputs = 0;
        for s in &linked.sources {
            let ours = |(i, _): (usize, &str)| {
                let rest = &s.text[i + 1..];
                let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '-');
                AT_RULES.contains(&&rest[..end.unwrap_or(rest.len())])
            };
            if s.text.match_indices('@').any(ours) {
                inputs += 1;
                custom_names(&s.text, &mut names);
            }
        }
        Tools { inputs, names }
    }

    /// Is this finding only about something that never reaches a browser?
    fn explain(&self, d: &Diagnostic, sources: &[Source]) -> bool {
        let at = &d.labels[0];
        let file = &sources[at.source];
        let text = at.span.of(&file.text);
        let word = text.trim_matches(|c: char| !c.is_alphanumeric());
        // `:global(.a)` with or without its contents.
        let word = word.split('(').next().unwrap_or(word);
        let component = !file.path.ends_with(".css") || file.path.ends_with(ENDING);
        match d.code {
            "UB0008" => AT_RULES.contains(&word),
            "UB0005" => FUNCTIONS.contains(&word) || text.starts_with("--"),
            "UB0004" => component && PROPERTIES.contains(&word),
            "UB0007" => {
                component
                    && (PSEUDOS.contains(&word) || text.contains(">>>") || text.contains("/deep/"))
            }
            "UB3004" => {
                let name = d.message.split('`').nth(1);
                name.is_some_and(|n| self.names.contains(n))
            }
            _ => false,
        }
    }
}

/// Every `--name` in a text.
fn custom_names(text: &str, out: &mut HashSet<String>) {
    let name = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let mut i = 0;
    while let Some(p) = text[i..].find("--") {
        let from = i + p;
        let end = text[from..]
            .find(|c| !name(c))
            .map_or(text.len(), |n| from + n);
        if end > from + 2 {
            out.insert(text[from..end].to_string());
        }
        i = end;
    }
}

/// Classes that scripts seem to add and remove. What wins over them, or loses
/// to them, may be otherwise a moment later.
fn toggled(markup: &[Source]) -> HashSet<&str> {
    const CALLS: [&str; 6] = [
        "classList",
        ".className",
        "addClass",
        "removeClass",
        "toggleClass",
        "hasClass",
    ];
    /// More than a call has, and little enough to read it for each.
    const LENGTH: usize = 300;
    let mut out = HashSet::new();
    for s in markup {
        for call in CALLS {
            for (i, _) in s.text.match_indices(call) {
                let rest = &s.text[i + call.len()..];
                let mut end = rest.len().min(LENGTH);
                while !rest.is_char_boundary(end) {
                    end -= 1;
                }
                let end = rest[..end].find([';', '\n']).unwrap_or(end);
                let part = |c: char| c.is_whitespace() || "\"'`,()[]{}=".contains(c);
                out.extend(rest[..end].split(part).filter(|w| !w.is_empty()));
            }
        }
    }
    out
}

fn without_effect(
    source: usize,
    file: &Source,
    styles: &Styles,
    toggled: &HashSet<&str>,
) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    // Where braces in a string are expressions.
    let braces = [".svelte", ".astro"].iter().any(|e| file.path.ends_with(e));
    let mut before: HashMap<String, usize> = HashMap::new();
    for element in scan(&file.text, script(file)) {
        // A component may do anything with its classes. In another language, as
        // in `{% if a %}b{% else %}c{% endif %}`, some may not be there.
        let mixed = !braces && !element.mixed.is_empty();
        if !element.native || mixed {
            continue;
        }
        let list = classes(&file.text, &element, braces);
        let odd = |c: &Class| c.name.contains(['<', '%', '?', '{', '$']);
        if list.merged || list.classes.len() < 2 || list.classes.iter().any(odd) {
            continue;
        }
        for class in &list.classes {
            if toggled.contains(class.name.as_str()) {
                continue;
            }
            let others: Vec<&str> = list
                .classes
                .iter()
                .filter(|o| o.name != class.name && o.accompanies(class))
                .map(|o| o.name.as_str())
                .collect();
            let Some((i, shadow)) = styles.shadow(&file.path, &class.name, &others) else {
                continue;
            };
            if shadow.by.iter().any(|(n, ..)| toggled.contains(n.as_str())) {
                continue;
            }
            let names: Vec<_> = shadow.by.iter().map(|b| format!("`{}`", b.0)).collect();
            let names = names.join(" and ");
            let key = format!("{} {names}", class.name);
            if let Some(&i) = before.get(&key) {
                out[i].also(source, class.span, "here too");
                continue;
            }
            before.insert(key, out.len());
            out.push(finding(source, class, &names, &shadow, &styles.effects[i]));
        }
    }
    out
}

fn finding(
    source: usize,
    class: &Class,
    names: &str,
    shadow: &Shadow,
    effects: &Effects,
) -> Diagnostic {
    let several = shadow.by.len() > 1;
    let m = format!(
        "`{}` does nothing here: {names} {} the same and {}",
        class.name,
        if several { "set" } else { "sets" },
        if several { "win" } else { "wins" },
    );
    // People expect the last class to win, and the order in the stylesheet says
    // otherwise. To win with more than the order is mostly what somebody wants.
    let severity = match shadow.criterion {
        Some(Criterion::Order) => Severity::Warning,
        _ => Severity::Info,
    };
    let mut d = Diagnostic::new("UB5001", severity, m, source, class.span).possible();
    for (_, winner, loser) in &shadow.by {
        let (w, l) = (effects.place(*winner), effects.place(*loser));
        d = d.label(w.0, w.1, "this wins").label(l.0, l.1, "over this");
    }
    let why = match shadow.criterion {
        Some(Criterion::Order) => {
            "it comes later in the stylesheet; the order of classes in markup does not decide"
        }
        Some(Criterion::Specificity) => "its selector is more specific",
        Some(Criterion::Importance) => "it is `!important`",
        Some(Criterion::Layer) => "its layer has precedence",
        _ => "the order of classes in markup does not decide",
    };
    d = d.note(why);
    if !class.when.is_empty() {
        d = d.note(format!("whenever: {}", class.conditions()));
    }
    d.help(format!(
        "remove `{}`, or {names} if that is the one you did not mean",
        class.name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_stay_in_place() {
        let src = "é<p style=\"top:0\">\n<style>a{}</style>";
        let e = embedded(src);
        let inline = only(src, &e.inline, "*{}");
        assert_eq!(inline.trim(), "*{top:0}");
        assert_eq!(inline.find("top:0"), src.find("top:0"));
        assert_eq!(inline.len(), src.len());
        for s in [only(src, &e.sheets, ""), without(src, &e.sheets)] {
            assert_eq!(s.len(), src.len());
        }
    }
}
