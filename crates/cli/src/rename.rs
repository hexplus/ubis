//! `ubis rename`

use crate::{CONFIG, Output, Result, everything};
use clap::Args;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use ubis_project::Config;
use ubis_project::fix::{Change, write};
use ubis_project::index::{Edit, Index, Renamed, Symbol};
use ubis_syntax::{Span, locate};

#[derive(Args)]
pub struct RenameArgs {
    /// `.name` for a class, `#name` for an ID, `--name` for a custom property,
    /// `@name` for an animation
    #[arg(allow_hyphen_values = true)]
    old: String,
    /// The new name; the sign before it can be left out, except for `--name`
    #[arg(allow_hyphen_values = true)]
    new: String,
    /// Files or directories; everything here if there are none
    paths: Vec<PathBuf>,
    /// The CSS Module, or the component with its own styles, that it is of
    #[arg(long, value_name = "FILE")]
    of: Option<PathBuf>,
    /// Change also what only may be this name
    #[arg(long)]
    possible: bool,
    /// Print the changes and write nothing
    #[arg(long)]
    dry_run: bool,
    /// Write also to files that git has no copy of as they are now
    #[arg(long)]
    allow_dirty: bool,
    #[arg(long, value_enum, default_value_t = Output::Human)]
    format: Output,
}

pub fn run(a: &RenameArgs) -> Result<bool> {
    let config = Config::load(Path::new(CONFIG))?;
    let index = Index::new(everything(&a.paths, &config)?, &|p| {
        ubis_project::files::read(p).ok()
    });
    let symbol = one(&index, &a.old, a.of.as_deref())?;
    let mut r = index.rename(&symbol, &a.new)?;
    if !a.possible {
        let (sure, rest): (Vec<Edit>, _) = r.edits.into_iter().partition(|e| e.doubt.is_none());
        r.edits = sure;
        let rest = rest.into_iter();
        r.left
            .extend(rest.map(|e| (e.source, e.span, e.doubt.unwrap_or_default())));
        r.left
            .sort_by_key(|(source, span, _)| (*source, span.start));
    }
    let changes = r.changes(&index);
    if !a.dry_run && !changes.is_empty() {
        crate::fix::guard(&changes, a.allow_dirty)?;
        write(&changes)?;
    }
    match a.format {
        Output::Json => println!("{:#}", to_json(&index, &r, &changes, a.dry_run)),
        Output::Human => print(&index, &symbol, &r, &changes, a),
    }
    Ok(true)
}

/// The one thing that is called so.
pub fn one(index: &Index, name: &str, of: Option<&Path>) -> Result<Symbol> {
    let mut all = index.named(name)?;
    if let Some(of) = of {
        let of = ubis_project::files::display(&ubis_compiler::clean(of));
        all.retain(|s| index.home(s) == Some(of.as_str()));
        if all.is_empty() {
            return Err(format!("`{of}` has no `{name}` of its own"));
        }
    }
    match &all[..] {
        [] => Err(format!("no stylesheet that was read has `{name}`")),
        [one] => Ok(one.clone()),
        // The one that is of no file.
        [first, ..] if index.home(first).is_none() => Ok(first.clone()),
        _ => {
            let mut m = format!("there is more than one `{name}`; say which:");
            for f in all.iter().filter_map(|s| index.home(s)) {
                m += &format!("\n  --of {f}");
            }
            Err(m)
        }
    }
}

fn place(index: &Index, source: usize, span: Span) -> (String, usize, usize) {
    let s = &index.sources[source];
    let (line, column) = locate(&s.text, span.start);
    (s.path.clone(), line, column)
}

fn print(index: &Index, s: &Symbol, r: &Renamed, changes: &[Change], a: &RenameArgs) {
    for c in changes {
        println!("{}", c.diff());
    }
    if !r.left.is_empty() {
        println!("not changed, look at these:");
    }
    for (source, span, why) in &r.left {
        let (file, line, column) = place(index, *source, *span);
        println!(
            "  {file}:{line}:{column} `{}`: {why}",
            span.of(&index.sources[*source].text)
        );
    }
    for n in &r.notes {
        println!("note: {n}");
    }
    println!(
        "{} {} place(s) of `{}` in {} file(s); {} left to you",
        if a.dry_run { "would change" } else { "changed" },
        r.edits.len(),
        s.written(),
        changes.len(),
        r.left.len(),
    );
}

fn to_json(index: &Index, r: &Renamed, changes: &[Change], dry_run: bool) -> Value {
    let at = |source: usize, span: Span| {
        let (file, line, column) = place(index, source, span);
        json!({ "file": file, "line": line, "column": column })
    };
    json!({
        "version": 1,
        "written": !dry_run && !changes.is_empty(),
        "files": changes.iter().map(|c| json!({
            "file": c.path, "diff": c.diff(),
        })).collect::<Vec<_>>(),
        "changed": r.edits.iter().map(|e| json!({
            "location": at(e.source, e.span), "possible": e.doubt,
        })).collect::<Vec<_>>(),
        "left": r.left.iter().map(|(source, span, why)| json!({
            "location": at(*source, *span), "reason": why,
        })).collect::<Vec<_>>(),
        "notes": r.notes,
    })
}
