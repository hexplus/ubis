//! Diagnostics for ordinary CSS files.

use crate::diagnostic::{Diagnostic, Edit, Severity, Source, suggest};
use crate::imports::{Linked, link};
use crate::ir::{IGNORED, Ir, build_imported};
use crate::suppress::{Severities, apply};
use crate::validity;
use std::collections::{BTreeSet, HashMap};
use ubis_cascade::Tri;
use ubis_cascade::precedence::Criterion;
use ubis_cascade::property::{overlap, write_set};
use ubis_cascade::selector::satisfiable;
use ubis_syntax::{Item, Kind, Sheet, lex};

pub struct Report {
    pub ir: Ir,
    pub diagnostics: Vec<Diagnostic>,
    /// How many findings comments leave out.
    pub ignored: usize,
}

/// Pairs of rules whose outcome rests on source order alone. Normal in CSS,
/// and exactly what breaks when files are reordered, so it is reported as a
/// measurement and not as a list of errors.
#[derive(Clone, Debug, Default)]
pub struct OrderDependence {
    pub proven: usize,
    pub possible: usize,
    pub compared: usize,
    /// The comparison budget ran out; counts are lower bounds.
    pub truncated: bool,
}

const MAX_COMPARISONS: usize = 400_000;

/// These files alone, without what they import.
pub fn analyze(sources: &[Source]) -> Report {
    let linked = link(sources.to_vec(), &|_, _| None);
    analyze_linked(&linked, &Severities::new(), Vec::new())
}

/// `levels` are what the project says about findings, and `more` is what others
/// found in these files, so that comments can ignore it too.
pub fn analyze_linked(linked: &Linked, levels: &Severities, more: Vec<Diagnostic>) -> Report {
    let (sources, sheets) = (&linked.sources, &linked.sheets);
    let ir = build_imported(linked);
    let mut diagnostics = more;
    for (i, sheet) in sheets.iter().enumerate() {
        syntax(i, sheet, &mut diagnostics);
        validity::check(i, &sources[i].text, sheet, &[], &mut diagnostics);
    }
    never_matches(&ir, &mut diagnostics);
    repeated(&ir, &mut diagnostics);
    undefined_vars(&ir, linked, &mut diagnostics);
    undefined_animations(&ir, linked, &mut diagnostics);
    ignored_imports(&ir, &mut diagnostics);
    // A file can be imported in several places.
    let mut seen = BTreeSet::new();
    diagnostics.retain(|d| {
        let at = &d.labels[0];
        seen.insert((d.code, at.source, at.span.start, d.message.clone()))
    });
    let ignored = apply(&mut diagnostics, sources, 0, levels, false, true);
    diagnostics.sort_by_key(|d| {
        (
            std::cmp::Reverse(d.severity),
            d.labels[0].source,
            d.labels[0].span.start,
        )
    });
    Report {
        ir,
        diagnostics,
        ignored,
    }
}

pub fn syntax(source: usize, sheet: &Sheet, out: &mut Vec<Diagnostic>) {
    // `--color-*: initial`, with which Tailwind clears its theme.
    fn clears(sheet: &Sheet, item: &Item) -> bool {
        let first = sheet
            .tokens
            .partition_point(|t| t.span.start < item.span().start);
        let mut kinds = sheet.tokens[first..].iter().map(|t| &t.kind);
        matches!(item, Item::Invalid(_))
            && matches!(kinds.next(), Some(Kind::Ident(n)) if n.starts_with("--"))
            && matches!(kinds.next(), Some(Kind::Delim('*')))
    }
    fn walk(source: usize, sheet: &Sheet, items: &[Item], out: &mut Vec<Diagnostic>) {
        for item in items {
            match item {
                Item::Invalid(i) => out.push(Diagnostic::new(
                    "UB0001",
                    Severity::Warning,
                    format!("browsers discard this: {}", i.reason),
                    source,
                    i.span,
                )),
                Item::Style(r) => {
                    let mut prelude = sheet.tokens[r.prelude_tokens.clone()].iter();
                    if let Some(t) = prelude.find(|t| t.kind == Kind::Semicolon) {
                        let reason = "the `;` becomes part of its selector";
                        out.push(Diagnostic::new(
                            "UB0001",
                            Severity::Warning,
                            format!("browsers discard the rule after this: {reason}"),
                            source,
                            t.span,
                        ));
                    }
                    walk(source, sheet, &r.items, out);
                }
                Item::At(r) if r.name == "theme" => {
                    let own = r.items.iter().filter(|i| !clears(sheet, i)).cloned();
                    walk(source, sheet, &own.collect::<Vec<_>>(), out);
                }
                Item::At(r) => walk(source, sheet, &r.items, out),
                Item::Declaration(_) => {}
            }
        }
    }
    walk(source, sheet, &sheet.items, out);
    for span in &sheet.unclosed {
        out.push(Diagnostic::new(
            "UB0002",
            Severity::Warning,
            "this is never closed",
            source,
            *span,
        ));
    }
    for span in &sheet.too_deep {
        out.push(Diagnostic::new(
            "UB0003",
            Severity::Error,
            "nested too deeply; the contents were not analyzed",
            source,
            *span,
        ));
    }
}

fn never_matches(ir: &Ir, out: &mut Vec<Diagnostic>) {
    let mut seen = BTreeSet::new();
    for r in &ir.rules {
        for s in r.selectors.iter().flatten() {
            if satisfiable(s) == Tri::No && seen.insert((r.source, r.span.start)) {
                out.push(Diagnostic::new(
                    "UB3003",
                    Severity::Warning,
                    format!("`{}` contains a selector that can never match", r.text),
                    r.source,
                    r.span,
                ));
            }
        }
    }
}

fn repeated(ir: &Ir, out: &mut Vec<Diagnostic>) {
    // Same block, same selector text, same importance: identical precedence
    // apart from order, so the later one always comes out ahead.
    let mut groups: HashMap<(u32, &str, bool), Vec<usize>> = HashMap::new();
    for (i, d) in ir.decls.iter().enumerate() {
        let r = ir.rule_of(d);
        groups
            .entry((r.block, &r.text, d.important))
            .or_default()
            .push(i);
    }
    for group in groups.values() {
        for (k, &i) in group.iter().enumerate() {
            let a = &ir.decls[i];
            let later = || group[k + 1..].iter().map(|&j| &ir.decls[j]);
            let source = ir.rule_of(a).source;
            if let Some(b) = later().find(|b| b.name == a.name && b.value == a.value) {
                // Another page may have only one of two files.
                let safe = ir.rule_of(b).source == source;
                out.push(
                    Diagnostic::new(
                        "UB3001",
                        Severity::Warning,
                        format!(
                            "`{}: {}` is repeated later for the same selector",
                            a.name, a.value
                        ),
                        source,
                        a.span,
                    )
                    .label(ir.rule_of(b).source, b.span, "this one always wins")
                    .fix(
                        safe,
                        vec![Edit {
                            source,
                            span: a.span,
                            text: String::new(),
                        }],
                    )
                    .help("remove the earlier one; `ubis fix` does this"),
                );
                continue;
            }
            // Within one rule a second value is the usual fallback pattern.
            let covers = |b: &&crate::ir::Decl| {
                b.rule != a.rule
                    && match (write_set(&a.name), write_set(&b.name)) {
                        (Some(x), Some(y)) => x.iter().all(|p| y.contains(p)),
                        _ => a.name == b.name,
                    }
            };
            if let Some(b) = later().find(covers) {
                out.push(
                    Diagnostic::new(
                        "UB3002",
                        Severity::Info,
                        format!(
                            "`{}` is set again by a later `{}` with the same selector",
                            a.name, b.name
                        ),
                        source,
                        a.span,
                    )
                    .possible()
                    .label(
                        ir.rule_of(b).source,
                        b.span,
                        "wins wherever its value is supported",
                    )
                    .note("kept by the optimizer: the earlier value may be a browser fallback"),
                );
            }
        }
    }
}

/// An `@import` in the wrong place brings nothing, without a word.
fn ignored_imports(ir: &Ir, out: &mut Vec<Diagnostic>) {
    for u in ir.unmodeled.iter().filter(|u| u.reason.ends_with(IGNORED)) {
        let d = Diagnostic::new("UB3005", Severity::Warning, &u.reason, u.source, u.span);
        out.push(d.help("write `@import \"file.css\";` at the start of the file"));
    }
}

/// Animations by a name that no `@keyframes` has.
fn undefined_animations(ir: &Ir, linked: &Linked, out: &mut Vec<Diagnostic>) {
    fn names(src: &str, items: &[Item], out: &mut BTreeSet<String>) {
        for item in items {
            match item {
                Item::At(r) if r.name.ends_with("keyframes") => {
                    let name = lex(r.prelude.of(src)).tokens.into_iter();
                    out.extend(name.filter_map(|t| match t.kind {
                        Kind::Ident(n) | Kind::String(n) => Some(n),
                        _ => None,
                    }));
                }
                Item::At(r) => names(src, &r.items, out),
                Item::Style(r) => names(src, &r.items, out),
                _ => {}
            }
        }
    }
    let mut defined = BTreeSet::new();
    for (s, sheet) in linked.sources.iter().zip(&linked.sheets) {
        names(&s.text, &sheet.items, &mut defined);
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut places = BTreeSet::new();
    for d in &ir.decls {
        if d.name != "animation" && d.name != "animation-name" {
            continue;
        }
        let source = ir.rule_of(d).source;
        let mut depth = 0;
        for t in lex(&d.value).tokens {
            let name = match t.kind {
                Kind::Function(_) | Kind::Open(_) => {
                    depth += 1;
                    continue;
                }
                Kind::Close(_) => {
                    depth -= 1;
                    continue;
                }
                Kind::Ident(n) | Kind::String(n) if depth == 0 => n,
                _ => continue,
            };
            // Vendors have names of their own, and words of the shorthand are none.
            if validity::accepted("animation-name", &name) != Tri::Yes
                || validity::animation_word(&name)
                || name.starts_with('-')
                || defined.contains(&name)
                || !places.insert((source, d.span.start, name.clone()))
            {
                continue;
            }
            if let Some(&i) = seen.get(&name) {
                out[i].also(source, d.span, "used here too");
                continue;
            }
            seen.insert(name.clone(), out.len());
            let m = format!("no `@keyframes {name}` is in the analyzed files");
            let x = Diagnostic::new("UB3006", Severity::Info, m, source, d.span)
                .possible()
                .note("without it nothing is animated. It may be in another stylesheet or in a script");
            out.push(suggest(x, &name, defined.iter().map(String::as_str)));
        }
    }
}

fn undefined_vars(ir: &Ir, linked: &Linked, out: &mut Vec<Diagnostic>) {
    let mut defined: BTreeSet<&str> = ir
        .decls
        .iter()
        .map(|d| d.name.as_str())
        .filter(|n| n.starts_with("--"))
        .collect();
    for (s, sheet) in linked.sources.iter().zip(&linked.sheets) {
        for item in &sheet.items {
            if let Item::At(r) = item
                && r.name == "property"
            {
                defined.insert(r.prelude.of(&s.text));
            }
        }
    }
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut places = BTreeSet::new();
    for d in &ir.decls {
        for v in &d.vars {
            let source = ir.rule_of(d).source;
            // A file can be imported twice, and a declaration nested in two rules.
            if v.has_fallback
                || defined.contains(v.name.as_str())
                || !places.insert((source, v.span.start))
            {
                continue;
            }
            if let Some(&i) = seen.get(v.name.as_str()) {
                out[i].also(source, v.span, "used here too");
                continue;
            }
            seen.insert(&v.name, out.len());
            out.push(
                Diagnostic::new(
                    "UB3004",
                    Severity::Info,
                    format!("`{}` is not defined in the analyzed files", v.name),
                    source,
                    v.span,
                )
                .possible()
                .note("it may be set by a script, an inline style or another stylesheet"),
            );
        }
    }
}

/// Takes longer than all checks, so only whoever shows it asks for it.
pub fn order_dependence(ir: &Ir) -> OrderDependence {
    // Bucket by written longhand; unknown properties only meet themselves
    // here, which can undercount but never invents a dependency.
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, d) in ir.decls.iter().enumerate() {
        match write_set(&d.name) {
            Some(set) => set
                .iter()
                .for_each(|p| buckets.entry((*p).into()).or_default().push(i)),
            None => buckets.entry(d.name.clone()).or_default().push(i),
        }
    }
    let mut keys: Vec<_> = buckets.keys().cloned().collect();
    keys.sort();
    let mut out = OrderDependence::default();
    let mut seen = BTreeSet::new();
    for key in keys {
        let bucket = &buckets[&key];
        for (k, &i) in bucket.iter().enumerate() {
            for &j in &bucket[k + 1..] {
                let (a, b) = (&ir.decls[i], &ir.decls[j]);
                let (ra, rb) = (ir.rule_of(a), ir.rule_of(b));
                if a.important != b.important
                    || ra.layer != rb.layer
                    || ra.text == rb.text
                    || (a.name == b.name && a.value == b.value)
                {
                    continue;
                }
                if out.compared == MAX_COMPARISONS {
                    out.truncated = true;
                    return out;
                }
                out.compared += 1;
                if overlap(&a.name, &b.name) == Tri::No {
                    continue;
                }
                let c = ir.compete(a, b);
                if matches!(c.winner, Some((_, Criterion::Order)))
                    && c.together != Tri::No
                    && seen.insert((a.rule, b.rule))
                {
                    match c.together {
                        Tri::Yes => out.proven += 1,
                        _ => out.possible += 1,
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(css: &str) -> Vec<&'static str> {
        let s = [Source {
            path: "t.css".into(),
            text: css.into(),
        }];
        analyze(&s).diagnostics.iter().map(|d| d.code).collect()
    }

    #[test]
    fn plain_css_findings() {
        assert_eq!(
            codes(".a{color:red} .b{color:blue} .a{color:red}"),
            ["UB3001"]
        );
        assert_eq!(codes(".a{color:red} .a{color:blue}"), ["UB3002"]);
        assert_eq!(codes(".a{margin-left:1px} .a{margin:0}"), ["UB3002"]);
        assert_eq!(codes(".a:not(.a){color:red}"), ["UB3003"]);
        assert_eq!(codes(".a{color:var(--x)}"), ["UB3004"]);
        assert_eq!(codes(".a{oops}"), ["UB0001"]);
        assert_eq!(
            codes("@theme{--color-*:initial;--*:initial;oops}"),
            ["UB0008", "UB0001"]
        );
        assert_eq!(codes(".a{animation: 1s fadein}"), ["UB3006"]);
        assert_eq!(codes("@keyframes x{} .a{animation-name: x, y}"), ["UB3006"]);
    }

    #[test]
    fn intentional_css_is_not_reported() {
        for ok in [
            ".a{color:red;color:oklch(.6 .2 30)}",       // fallback
            ".a{color:red} .a:hover{color:blue}",        // state
            ".a{color:red} @media print{.a{color:red}}", // other context
            ".a{margin:0} .a{margin-left:1px}",          // refinement
            ".a{color:red} .a{color:red!important}",     // importance
            ".a{color:var(--x,red)}",
            ".a{&:hover{color:red}} .b{&:hover{color:red}}", // different parents
            "@media print{@keyframes in{}} .a{animation: in 1s ease-in-out infinite, none}",
            ".a{animation-name: var(--x, a); animation: -x-y 1s cubic-bezier(0, 0, 1, 1)}",
            "@property --x{syntax:'*';inherits:false} .a{color:var(--x)}",
        ] {
            assert_eq!(codes(ok), Vec::<&str>::new(), "{ok}");
        }
    }

    #[test]
    fn order_dependence_counts_rule_pairs() {
        let s = |t: &str| {
            [Source {
                path: "t.css".into(),
                text: t.into(),
            }]
        };
        let r = analyze(&s(
            ".a{color:red;margin:0} .b{color:blue;margin:1px} #c{color:tan}",
        ));
        let order = order_dependence(&r.ir);
        assert_eq!((order.proven, order.possible), (1, 0));
    }
}
