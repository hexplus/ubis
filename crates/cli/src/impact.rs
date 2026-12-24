//! `ubis impact`

use crate::{CONFIG, Output, Result, everything, rename::one, written};
use clap::Args;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use ubis_project::Config;
use ubis_project::discover::Found;
use ubis_project::files;
use ubis_project::impact::{Elements, Impact, Rule, Start, impact, impact_of};
use ubis_project::index::{Index, Place};
use ubis_project::verify::since;
use ubis_syntax::{Span, locate};

/// Lines of each list that are printed.
const MOST: usize = 20;
/// Places that are printed for each name.
const PLACES: usize = 5;

#[derive(Args)]
pub struct ImpactArgs {
    /// `.name` for a class, `#name` for an ID, `--name` for a custom property,
    /// `@name` for an animation; or a file, or `FILE:LINE`
    #[arg(allow_hyphen_values = true, value_name = "NAME|FILE[:LINE]")]
    what: Option<String>,
    /// Files or directories to look in; everything here if there are none
    paths: Vec<PathBuf>,
    /// Whatever changed since this branch, tag or commit and the present one
    /// part
    #[arg(long, value_name = "COMMIT")]
    since: Option<String>,
    /// The CSS Module, or the component with its own styles, that a name is of
    #[arg(long, value_name = "FILE")]
    of: Option<PathBuf>,
    #[arg(long, value_enum, default_value_t = Output::Human)]
    format: Output,
}

pub fn run(a: &ImpactArgs) -> Result<bool> {
    let config = Config::load(Path::new(CONFIG))?;
    let read = |p: &Path| files::read(p).ok();
    let (index, found) = match (&a.since, &a.what) {
        (Some(commit), first) => {
            let first = first.iter().map(PathBuf::from);
            let paths: Vec<PathBuf> = first.chain(a.paths.iter().cloned()).collect();
            let now = plain(everything(&paths, &config)?);
            let here = vec![PathBuf::from(".")];
            let paths = if paths.is_empty() { here } else { paths };
            let change = since(&paths, written(&config).as_slice(), commit, now.clone())?;
            let index = Index::new(now, &read);
            let found = impact_of(&index, &change);
            (index, found)
        }
        (None, Some(what)) => {
            let index = Index::new(everything(&a.paths, &config)?, &read);
            let start = start(&index, what, a.of.as_deref())?;
            let found = impact(&index, &[start]);
            (index, found)
        }
        _ => {
            return Err(
                "name a class, a custom property or a file, or a commit with --since".into(),
            );
        }
    };
    let shown = Shown {
        index: &index,
        found: &found,
    };
    match a.format {
        Output::Json => println!("{:#}", shown.to_json()),
        Output::Human => shown.print(),
    }
    Ok(true)
}

/// As `verify` compares them.
fn plain(mut found: Found) -> Found {
    for s in found.css.iter_mut().chain(&mut found.markup) {
        if s.text.contains("\r\n") {
            s.text = s.text.replace("\r\n", "\n");
        }
    }
    found
}

fn start(index: &Index, what: &str, of: Option<&Path>) -> Result<Start> {
    let source = |path: &str| index.source(&files::display(&ubis_compiler::clean(Path::new(path))));
    // `.btn` is a class, and `./btn` a file.
    if let Some(i) = source(what) {
        return Ok(Start::File(i));
    }
    let (path, line) = what.rsplit_once(':').unwrap_or((what, ""));
    if let (Some(i), Ok(line)) = (source(path), line.parse::<usize>()) {
        let text = &index.sources[i].text;
        let mut lines = text.split_inclusive('\n');
        let before: usize = lines.by_ref().take(line.max(1) - 1).map(str::len).sum();
        let Some(text) = lines.next() else {
            return Err(format!("{path} has no line {line}"));
        };
        let blank = text.len() - text.trim_start().len();
        return Ok(Start::Place(i, before + blank));
    }
    if Path::new(what).is_file() {
        return Err(format!("`{what}` is not among the files that are read"));
    }
    one(index, what, of).map(Start::Name)
}

struct Shown<'a> {
    index: &'a Index,
    found: &'a Impact,
}

impl Shown<'_> {
    fn at(&self, source: usize, start: usize) -> (String, usize, usize) {
        let s = &self.index.sources[source];
        let (line, column) = locate(&s.text, start);
        (s.path.clone(), line, column)
    }

    fn rule_at(&self, r: &Rule) -> (String, usize, usize) {
        if !r.at.old {
            return self.at(r.at.source, r.at.start);
        }
        let s = &self.found.before[r.at.source];
        let (line, column) = locate(&s.text, r.at.start);
        (s.path.clone(), line, column)
    }

    fn print(&self) {
        let f = self.found;
        if !f.given.is_empty() {
            println!("given in:");
        }
        for p in f.given.iter().take(PLACES) {
            println!("  {}", self.place(p));
        }
        more(f.given.len(), PLACES);
        if !f.rules.is_empty() {
            println!("{} rule(s):", f.rules.len());
        }
        for r in f.rules.iter().take(MOST) {
            let (file, line, column) = self.rule_at(r);
            let old = if r.at.old { " (as it was)" } else { "" };
            let what = match r.declarations.is_empty() {
                true => String::new(),
                false => format!(" {{ {} }}", r.declarations.join("; ")),
            };
            let through = match r.through.is_empty() {
                true => String::new(),
                false => format!("  through {}", r.through.join(", ")),
            };
            println!(
                "  {file}:{line}:{column}{old}  {}{through}",
                short(&format!("{}{what}", r.head))
            );
        }
        more(f.rules.len(), MOST);

        // Names with nothing in the markup come last, on one line.
        let (some, none): (Vec<&Elements>, Vec<&Elements>) =
            f.elements.iter().partition(|e| !e.places.is_empty());
        if !some.is_empty() {
            println!("elements:");
        }
        for e in some.iter().take(MOST) {
            println!("  {}{}", self.name(e), scope(e));
            for p in e.places.iter().take(PLACES) {
                println!("    {}", self.place(p));
            }
            if e.places.len() > PLACES {
                println!("    … and {} more", e.places.len() - PLACES);
            }
        }
        more(some.len(), MOST);
        if !none.is_empty() {
            let names: Vec<String> = none.iter().take(MOST).map(|e| self.name(e)).collect();
            let rest = if none.len() > MOST { ", …" } else { "" };
            println!("not found in markup: {}{rest}", names.join(", "));
        }
        if !f.uses.is_empty() {
            println!("used directly in markup and scripts:");
        }
        for (name, p) in f.uses.iter().take(MOST) {
            println!("  {name}  {}", self.place(p));
        }
        more(f.uses.len(), MOST);
        if !f.open.is_empty() {
            println!("not known:");
        }
        for o in f.open.iter().take(MOST) {
            println!("  {}", short(o));
        }
        more(f.open.len(), MOST);
        let files: BTreeSet<usize> = f
            .elements
            .iter()
            .flat_map(|e| &e.places)
            .map(|p| p.source)
            .collect();
        if f.rules.is_empty() && f.elements.is_empty() && f.uses.is_empty() && f.open.is_empty() {
            println!("nothing depends on it");
        } else if !f.rules.is_empty() {
            println!(
                "{} rule(s), and elements in {} file(s)",
                f.rules.len(),
                files.len()
            );
        }
    }

    fn name(&self, e: &Elements) -> String {
        match &e.of {
            Some(f) => format!("{} of {f}", e.name),
            None => e.name.clone(),
        }
    }

    fn place(&self, p: &Place) -> String {
        let (file, line, column) = self.at(p.source, p.span.start);
        match &p.doubt {
            Some(why) => format!("{file}:{line}:{column}  perhaps: {why}"),
            None => format!("{file}:{line}:{column}"),
        }
    }

    fn to_json(&self) -> Value {
        let at = |(file, line, column): (String, usize, usize)| json!({ "file": file, "line": line, "column": column });
        let place = |p: &Place| {
            let Span { start, .. } = p.span;
            json!({ "location": at(self.at(p.source, start)), "possible": p.doubt })
        };
        let f = self.found;
        json!({
            "version": 1,
            "given": f.given.iter().map(place).collect::<Vec<_>>(),
            "rules": f.rules.iter().map(|r| json!({
                "location": at(self.rule_at(r)),
                "before": r.at.old,
                "rule": r.head,
                "declarations": r.declarations,
                "through": r.through,
            })).collect::<Vec<_>>(),
            "elements": f.elements.iter().map(|e| json!({
                "name": e.name,
                "of": e.of,
                "themselves": e.on,
                "inside": e.inside,
                "after": e.after,
                "places": e.places.iter().map(place).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "uses": f.uses.iter().map(|(name, p)| json!({
                "name": name, "place": place(p),
            })).collect::<Vec<_>>(),
            "unknown": f.open,
        })
    }
}

fn scope(e: &Elements) -> &'static str {
    match (e.on, e.inside, e.after) {
        (true, false, false) => "",
        (true, true, false) => ", and what is inside",
        (true, false, true) => ", and what comes after",
        (false, true, false) => ": what is inside",
        (false, false, true) => ": what comes after",
        (false, true, true) => ": what is inside or comes after",
        (true, true, true) => ", and what is inside or comes after",
        (false, false, false) => "",
    }
}

fn more(all: usize, shown: usize) {
    if all > shown {
        println!("  … and {} more; --format json has all", all - shown);
    }
}

fn short(text: &str) -> String {
    const LENGTH: usize = 160;
    match text.char_indices().nth(LENGTH) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}
