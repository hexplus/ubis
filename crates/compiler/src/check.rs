//! Contract validation: names resolve, graphs are acyclic, definitions exist.

use crate::model::*;
use crate::parse::DIRECTIVES;
use crate::types::{self, value_kind};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap};
use ubis_analysis::{Diagnostic, Severity, Source, ir::var_refs};
use ubis_syntax::{Item, Span, lex, selector::parse_list};

pub fn check(model: &mut Model, sources: &[Source], out: &mut Vec<Diagnostic>) {
    for (i, r) in model.recipes.iter().enumerate() {
        model.by_name.entry(r.name.clone()).or_insert(i);
    }
    tokens(model, sources, out);
    types::check(model, sources, out);
    recipes(model, sources, out);
    order(model, out);
}

fn diag(code: &'static str, severity: Severity, at: At, message: String) -> Diagnostic {
    Diagnostic::new(code, severity, message, at.source, at.span)
}

fn error(code: &'static str, at: At, message: String) -> Diagnostic {
    diag(code, Severity::Error, at, message)
}

fn tokens(model: &mut Model, sources: &[Source], out: &mut Vec<Diagnostic>) {
    let base = first_of(&model.tokens);
    for (i, t) in model.tokens.iter().enumerate() {
        let first = &model.tokens[base[t.name.as_str()]];
        if first.at != model.tokens[i].at {
            out.push(
                error(
                    "UB1205",
                    t.at,
                    format!("token `{}` is defined twice", t.name),
                )
                .label(first.at.source, first.at.span, "first definition"),
            );
        }
    }
    cycles(&model.tokens, None, out);

    let text = |at: At| at.span.of(&sources[at.source].text);
    let all = model.tokens.clone();
    for (i, theme) in model.themes.iter().enumerate() {
        if model.themes[..i].iter().any(|t| t.name == theme.name) {
            out.push(error(
                "UB1103",
                theme.at,
                format!("theme `{}` is defined twice", theme.name),
            ));
        }
    }
    for theme in &mut model.themes {
        for t in &theme.tokens {
            let Some(base) = base.get(t.name.as_str()).map(|i| &all[*i]) else {
                let names = all.iter().map(|t| t.name.as_str());
                out.push(suggest(
                    error(
                        "UB1203",
                        t.at,
                        format!(
                            "theme `{}` sets `{}`, which is not a token",
                            theme.name, t.name
                        ),
                    ),
                    &t.name,
                    names,
                ));
                continue;
            };
            let (a, b) = (value_kind(text(base.value)), value_kind(text(t.value)));
            if base.kind.is_none() && a != "other" && b != "other" && a != b {
                out.push(
                    diag(
                        "UB1204",
                        Severity::Warning,
                        t.at,
                        format!(
                            "`{}` is a {a}, but theme `{}` makes it a {b}",
                            t.name, theme.name
                        ),
                    )
                    .label(base.at.source, base.at.span, "token definition"),
                );
            }
        }
        // Everything reachable backwards from an overridden token.
        let mut touched: BTreeSet<&str> = theme.tokens.iter().map(|t| t.name.as_str()).collect();
        let own = first_of(&theme.tokens);
        loop {
            let before = touched.len();
            for t in &all {
                if t.refs.iter().any(|r| touched.contains(r.as_str())) {
                    touched.insert(&t.name);
                }
            }
            if touched.len() == before {
                break;
            }
        }
        theme.dependents = (0..all.len())
            .filter(|i| {
                let n = all[*i].name.as_str();
                touched.contains(n) && !own.contains_key(n)
            })
            .collect();
        // The theme can close a cycle the base set does not have.
        let merged: Vec<Token> = all
            .iter()
            .map(|b| {
                let t = own.get(b.name.as_str()).map(|i| &theme.tokens[*i]);
                t.unwrap_or(b).clone()
            })
            .collect();
        if !theme.tokens.is_empty() {
            cycles(&merged, Some(theme), out);
        }
    }
}

/// Where each name is defined first.
fn first_of(tokens: &[Token]) -> HashMap<&str, usize> {
    let named = tokens.iter().enumerate().rev();
    named.map(|(i, t)| (t.name.as_str(), i)).collect()
}

fn cycles(tokens: &[Token], theme: Option<&Theme>, out: &mut Vec<Diagnostic>) {
    let index = first_of(tokens);
    let mut done = vec![false; tokens.len()];
    for start in 0..tokens.len() {
        let mut path: Vec<usize> = Vec::new();
        // Depth-first with an explicit stack of (node, next edge).
        let mut stack = vec![(start, 0)];
        while let Some((node, edge)) = stack.pop() {
            if edge == 0 {
                if done[node] {
                    continue;
                }
                if let Some(p) = path.iter().position(|n| *n == node) {
                    let names: Vec<_> = path[p..]
                        .iter()
                        .chain([&node])
                        .map(|i| tokens[*i].name.as_str())
                        .collect();
                    let t = &tokens[node];
                    // Report a base cycle once, not again for every theme.
                    if theme.is_none_or(|th| {
                        path[p..]
                            .iter()
                            .any(|i| th.tokens.iter().any(|t| t.at == tokens[*i].at))
                    }) {
                        let mut d = error(
                            "UB1202",
                            t.at,
                            format!("tokens refer to each other: {}", names.join(" -> ")),
                        );
                        if let Some(th) = theme {
                            d = d.note(format!("only when theme `{}` is active", th.name));
                        }
                        out.push(d);
                    }
                    continue;
                }
                path.push(node);
            }
            match tokens[node].refs.get(edge) {
                Some(r) => {
                    stack.push((node, edge + 1));
                    if let Some(&next) = index.get(r.as_str()) {
                        stack.push((next, 0));
                    }
                }
                None => {
                    done[node] = true;
                    path.pop();
                }
            }
        }
    }
}

fn recipes(model: &Model, sources: &[Source], out: &mut Vec<Diagnostic>) {
    let known: BTreeSet<&str> = model
        .tokens
        .iter()
        .map(|t| t.name.as_str())
        .chain(model.local_vars.iter().map(String::as_str))
        .collect();
    // Whole files at once: covers tokens, themes, recipes and plain CSS. One
    // finding per name, because the cause is one.
    let mut undefined: Vec<(String, Vec<(usize, Span)>)> = Vec::new();
    let mut position: HashMap<String, usize> = HashMap::new();
    for (i, s) in sources.iter().enumerate() {
        for v in var_refs(&lex(&s.text).tokens) {
            if v.has_fallback || known.contains(v.name.as_str()) {
                continue;
            }
            let at = *position.entry(v.name.clone()).or_insert_with(|| {
                undefined.push((v.name, Vec::new()));
                undefined.len() - 1
            });
            undefined[at].1.push((i, v.span));
        }
    }
    for (name, uses) in undefined {
        let (first, others) = uses.split_first().expect("found by a use");
        let m = format!("`{name}` is not a defined token");
        let mut d = Diagnostic::new("UB1201", Severity::Warning, m, first.0, first.1).possible();
        for (source, span) in others.iter().take(2) {
            d = d.label(*source, *span, "used here too");
        }
        if others.len() > 2 {
            d = d.note(format!("and in {} more places", others.len() - 2));
        }
        d = suggest(d, &name, known.iter().copied());
        if d.help.is_none() {
            d = d.help("add it to `@tokens`; if markup or a script sets it, declare it with `@property` or use a fallback");
        }
        out.push(d);
    }

    for (i, r) in model.recipes.iter().enumerate() {
        let first = &model.recipes[model.by_name[&r.name]];
        if model.by_name[&r.name] != i {
            out.push(
                error(
                    "UB1103",
                    r.at,
                    format!("recipe `{}` is defined twice", r.name),
                )
                .label(first.at.source, first.at.span, "first definition"),
            );
        }
        axes(r, out);
        for slots in [&r.slots]
            .into_iter()
            .chain(r.variants.iter().map(|v| &v.slots))
        {
            for (k, s) in slots.iter().enumerate() {
                if slots[..k].iter().any(|o| o.name == s.name) {
                    out.push(error(
                        "UB1103",
                        s.at,
                        format!("slot `{}` is defined twice", s.name),
                    ));
                }
            }
        }
        for s in r.variants.iter().flat_map(|v| &v.slots) {
            if !r.slots.iter().any(|o| o.name == s.name) {
                let d = error(
                    "UB1102",
                    s.at,
                    format!("`{}` has no slot `{}`", r.name, s.name),
                );
                let known = r.slots.iter().map(|o| o.name.as_str());
                out.push(suggest(d, &s.name, known).note(format!(
                    "declare it in the recipe: `@slot {} {{ ... }}`, which may be empty",
                    s.name
                )));
            }
        }
        for c in &r.compose {
            if model.recipe(&c.name).is_none() {
                let d = error(
                    "UB1107",
                    c.at,
                    format!("there is no recipe named `{}`", c.name),
                );
                out.push(suggest(
                    d,
                    &c.name,
                    model.recipes.iter().map(|r| r.name.as_str()),
                ));
            }
        }
        if let (Some(o), true) = (r.overrides.first(), r.compose.is_empty()) {
            let m = "@override has no effect without @compose".to_string();
            out.push(diag("UB2103", Severity::Warning, o.at, m));
        }
        let source = r.at.source;
        let bodies = [&r.base]
            .into_iter()
            .chain(r.variants.iter().map(|v| &v.items))
            .chain(r.slots.iter().map(|s| &s.items))
            .chain(r.variants.iter().flat_map(|v| &v.slots).map(|s| &s.items));
        for items in bodies {
            selectors(items, source, &sources[source].text, out);
        }
    }
}

fn axes(r: &Recipe, out: &mut Vec<Diagnostic>) {
    for (i, a) in r.axes.iter().enumerate() {
        if r.axes[..i].iter().any(|o| o.name == a.name) {
            out.push(error(
                "UB1103",
                a.at,
                format!("axis `{}` is defined twice", a.name),
            ));
        }
        for (k, v) in a.values.iter().enumerate() {
            if a.values[..k].contains(v) {
                out.push(error(
                    "UB1103",
                    a.at,
                    format!("value `{v}` is listed twice"),
                ));
            }
            let used = r.variants.iter().any(|x| {
                x.when
                    .iter()
                    .any(|(name, values)| *name == a.name && values.contains(v))
            });
            // An undefined default is just the base styles.
            if !used && a.default.as_ref() != Some(v) {
                out.push(
                    diag(
                        "UB1104",
                        Severity::Warning,
                        a.at,
                        format!("`{}` declares {}({v}) but never defines it", r.name, a.name),
                    )
                    .help(format!(
                        "add `@variant {}({v}) {{ ... }}`; an empty block says it is intentional",
                        a.name
                    )),
                );
            }
        }
        if let Some(d) = &a.default
            && !a.values.contains(d)
        {
            out.push(error(
                "UB1106",
                a.at,
                format!("default `{d}` is not one of the values"),
            ));
        }
    }
    for v in &r.variants {
        for (k, (name, values)) in v.when.iter().enumerate() {
            let Some(axis) = r.axes.iter().find(|a| a.name == *name) else {
                let d = error("UB1102", v.at, format!("`{}` has no axis `{name}`", r.name));
                out.push(suggest(d, name, r.axes.iter().map(|a| a.name.as_str())));
                continue;
            };
            if v.when[..k].iter().any(|w| w.0 == *name) {
                out.push(error(
                    "UB1102",
                    v.at,
                    format!("axis `{name}` appears twice"),
                ));
            }
            for value in values.iter().filter(|x| !axis.values.contains(x)) {
                let d = error(
                    "UB1102",
                    v.at,
                    format!("axis `{name}` has no value `{value}`"),
                );
                out.push(suggest(d, value, axis.values.iter().map(String::as_str)));
            }
        }
    }
}

fn selectors(items: &[Item], source: usize, src: &str, out: &mut Vec<Diagnostic>) {
    // Any parent will do: only the syntax is checked here.
    let parent = parse_list(".x", None).unwrap_or_default();
    for item in items {
        match item {
            Item::Style(r) => {
                let text = r.prelude.of(src);
                if let Err(e) = parse_list(text, Some(&parent)) {
                    out.push(Diagnostic::new(
                        "UB1105",
                        Severity::Error,
                        format!("cannot use selector `{text}`: {}", e.message),
                        source,
                        r.prelude,
                    ));
                }
                selectors(&r.items, source, src, out);
            }
            Item::At(r) => {
                let known =
                    ["media", "supports", "container", "starting-style"].contains(&r.name.as_str());
                if known && r.body.is_some() {
                    selectors(&r.items, source, src, out);
                } else if !DIRECTIVES.contains(&r.name.as_str()) {
                    out.push(
                        Diagnostic::new(
                            "UB1108",
                            Severity::Error,
                            format!("@{} is not supported inside a recipe", r.name),
                            source,
                            r.name_span,
                        )
                        .help("move it to the top level of the file"),
                    );
                }
            }
            _ => {}
        }
    }
}

/// Emission order: composed recipes before the composing one, and the entries
/// of one `@compose` list in the order written.
fn order(model: &mut Model, out: &mut Vec<Diagnostic>) {
    let n = model.recipes.len();
    let mut edges: Vec<(usize, usize, bool)> = Vec::new();
    for (i, r) in model.recipes.iter().enumerate() {
        let list: Vec<usize> = r
            .compose
            .iter()
            .filter_map(|c| model.recipe(&c.name))
            .collect();
        edges.extend(list.iter().map(|c| (*c, i, true)));
        edges.extend(list.windows(2).map(|w| (w[0], w[1], false)));
    }
    // Of those that may come next, always the first in the source.
    let sort = |edges: &[(usize, usize, bool)]| {
        let mut waits = vec![0; n];
        let mut before = vec![Vec::new(); n];
        for &(a, b, _) in edges {
            waits[b] += 1;
            before[a].push(b);
        }
        let mut ready: BinaryHeap<_> = (0..n).filter(|i| waits[*i] == 0).map(Reverse).collect();
        let mut done = Vec::new();
        while let Some(Reverse(next)) = ready.pop() {
            done.push(next);
            for &b in &before[next] {
                waits[b] -= 1;
                if waits[b] == 0 {
                    ready.push(Reverse(b));
                }
            }
        }
        done
    };
    model.order = sort(&edges);
    model.rank = vec![usize::MAX; n];
    for (k, &r) in model.order.iter().enumerate() {
        model.rank[r] = k;
    }
    if model.order.len() == n {
        return;
    }
    let compose_only: Vec<_> = edges.iter().copied().filter(|e| e.2).collect();
    let by_compose = sort(&compose_only);
    let (code, what, stuck) = if by_compose.len() < n {
        ("UB1301", "recipes compose each other", by_compose)
    } else {
        (
            "UB1302",
            "@compose lists ask for contradictory orders",
            model.order.clone(),
        )
    };
    let names: Vec<_> = (0..n)
        .filter(|i| !stuck.contains(i))
        .map(|i| (i, format!("`{}`", model.recipes[i].name)))
        .collect();
    let list: Vec<_> = names.iter().map(|n| n.1.clone()).collect();
    let at = model.recipes[names[0].0].at;
    out.push(error(
        code,
        at,
        format!("{what}; involved: {}", list.join(", ")),
    ));
}

/// Add "did you mean" when something close exists.
pub fn suggest<'a>(d: Diagnostic, name: &str, known: impl Iterator<Item = &'a str>) -> Diagnostic {
    let best = known.map(|k| (distance(name, k), k)).min();
    match best {
        Some((n, k)) if n <= 2.max(name.len() / 4) => {
            d.typo(name, k).help(format!("did you mean `{k}`?"))
        }
        _ => d,
    }
}

/// Edits between two names, counting swapped neighbours as one.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let swap = i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1];
                let change = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
                let best = change.min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
                if swap {
                    best.min(rows[i - 2][j - 2] + 1)
                } else {
                    best
                }
            };
        }
    }
    rows[a.len()][b.len()]
}
