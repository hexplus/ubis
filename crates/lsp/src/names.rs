//! Names in ordinary CSS and markup: what is behind one, where it is, and
//! changing it.

use crate::place::range;
use serde_json::{Value, json};
use ubis_analysis::Source;
use ubis_project::index::{Index, Place, Renamed, Space, Symbol};
use ubis_syntax::{Span, locate};

/// Definitions that a hover shows.
const MOST: usize = 5;
/// Places that a message names.
const NAMED: usize = 8;

/// Markdown. `None` if no stylesheet has it. Paths are below `prefix`.
pub fn hover(index: &Index, s: &Symbol, prefix: &str) -> Option<String> {
    let places = index.places(s);
    let sure = |p: &&Place| p.doubt.is_none();
    let definitions: Vec<&Place> = places.iter().filter(|p| p.definition).collect();
    if definitions.is_empty() {
        return None;
    }
    let short = |path: &str| path.strip_prefix(prefix).unwrap_or(path).to_string();
    let uses = places.iter().filter(sure).filter(|p| !p.definition).count();
    let maybe = places.iter().filter(|p| p.doubt.is_some()).count();
    let mut out = format!("**{}**", s.written());
    if let Some(home) = index.home(s) {
        out += &format!(" of `{}`", short(home));
    }
    let what = match s.space {
        Space::Property => "value",
        Space::Animation => "animation",
        _ => "selector",
    };
    let many = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    out += &format!(
        ": in {}, used in {}",
        many(definitions.len(), what),
        many(uses, "place")
    );
    if maybe > 0 {
        out += &format!(", and perhaps in {maybe} more");
    }
    let mut seen = Vec::new();
    for p in &definitions {
        let Some(rule) = index.rule(p) else { continue };
        if seen.contains(&(p.source, rule.span)) {
            continue; // `.a:hover, .a:focus`
        }
        seen.push((p.source, rule.span));
        if seen.len() > MOST {
            out += "\n\nand more";
            break;
        }
        let file = &index.sources[p.source];
        let line = locate(&file.text, p.span.start).0;
        out += &format!(
            "\n\n{}:{line}\n```css\n{}\n```",
            short(&file.path),
            rule.text
        );
    }
    Some(out)
}

/// The places as the protocol has them, with those that only have the word if
/// `possible`.
pub fn locations(
    index: &Index,
    s: &Symbol,
    wanted: &dyn Fn(&Place) -> bool,
    address: &dyn Fn(&Source) -> String,
) -> Vec<Value> {
    let places = index.places(s);
    let show = |p: &Place| {
        let file = &index.sources[p.source];
        json!({ "uri": address(file), "range": range(&file.text, p.span) })
    };
    places.iter().filter(|p| wanted(p)).map(show).collect()
}

/// The edit; and what to tell somebody about the rest. With `annotated` the
/// editor asks about the uncertain changes, and otherwise they are left out.
pub fn edit(
    index: &Index,
    s: &Symbol,
    r: Renamed,
    annotated: bool,
    prefix: &str,
    address: &dyn Fn(&Source) -> String,
) -> (Value, Option<String>) {
    let mut left = r.left;
    let mut files: Vec<(usize, Vec<Value>)> = Vec::new();
    for e in r.edits {
        if let (Some(why), false) = (&e.doubt, annotated) {
            left.push((e.source, e.span, why.clone()));
            continue;
        }
        let mut one = json!({
            "range": range(&index.sources[e.source].text, e.span),
            "newText": e.text,
        });
        if e.doubt.is_some() {
            one["annotationId"] = json!("possible");
        }
        match files.iter_mut().find(|f| f.0 == e.source) {
            Some(f) => f.1.push(one),
            None => files.push((e.source, vec![one])),
        }
    }
    let uri = |source: usize| address(&index.sources[source]);
    let edit = if annotated {
        let changes: Vec<Value> = files
            .into_iter()
            .map(|(source, edits)| {
                json!({
                    "textDocument": { "uri": uri(source), "version": null },
                    "edits": edits,
                })
            })
            .collect();
        json!({
            "documentChanges": changes,
            "changeAnnotations": { "possible": {
                "label": format!("Perhaps `{}`", s.written()),
                "description": "a string or an attribute with this word",
                "needsConfirmation": true,
            }},
        })
    } else {
        let changes = files
            .into_iter()
            .map(|(source, edits)| (uri(source), json!(edits)));
        json!({ "changes": changes.collect::<serde_json::Map<_, _>>() })
    };
    let mut said = String::new();
    if !left.is_empty() {
        said = format!(
            "Ubis renamed `{}`, but not in {} place(s). Look at these:",
            s.written(),
            left.len()
        );
        for (source, span, why) in left.iter().take(NAMED) {
            said += &format!("\n{}: {why}", line(index, *source, *span, prefix));
        }
        if left.len() > NAMED {
            said += "\nand more; `ubis rename --dry-run` lists all";
        }
    }
    for n in r.notes {
        said += if said.is_empty() { "" } else { "\n" };
        said += &format!("Note: {n}");
    }
    (edit, (!said.is_empty()).then_some(said))
}

fn line(index: &Index, source: usize, span: Span, prefix: &str) -> String {
    let file = &index.sources[source];
    let line = locate(&file.text, span.start).0;
    format!(
        "{}:{line}",
        file.path.strip_prefix(prefix).unwrap_or(&file.path)
    )
}
