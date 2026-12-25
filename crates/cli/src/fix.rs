//! `ubis fix`

use crate::{CONFIG, Output, Result, everything};
use clap::Args;
use serde_json::{Value, json};
use std::io::{BufRead, Write, stderr, stdin};
use std::path::{Path, PathBuf};
use ubis_analysis::{Diagnostic, Fix, Severity};
use ubis_project::Config;
use ubis_project::fix::{Change, Choice, Plan, plan, unsaved, write};
use ubis_project::site::Site;

#[derive(Args)]
pub struct FixArgs {
    /// Files or directories; everything here if there are none
    paths: Vec<PathBuf>,
    /// Make suggested corrections too, such as of misspelled names. They
    /// change what browsers show
    #[arg(long, conflicts_with = "interactive")]
    suggested: bool,
    /// Ask for each suggested correction
    #[arg(long, conflicts_with = "format")]
    interactive: bool,
    /// Only corrections of these findings, as in `UB3001`
    #[arg(long)]
    code: Vec<String>,
    /// Print the changes and write nothing
    #[arg(long)]
    dry_run: bool,
    /// Write also to files that git has no copy of as they are now
    #[arg(long)]
    allow_dirty: bool,
    #[arg(long, value_enum, default_value_t = Output::Human)]
    format: Output,
}

const SUGGESTED: &str = "changes what browsers show: --suggested makes it";

pub fn run(a: &FixArgs) -> Result<bool> {
    let codes: Vec<String> = a.code.iter().map(|c| c.to_ascii_uppercase()).collect();
    if let Some(c) = codes
        .iter()
        .find(|c| ubis_analysis::codes::find(c).is_none())
    {
        return Err(format!("there is no finding `{c}`"));
    }
    let config = Config::load(Path::new(CONFIG))?;
    let found = everything(&a.paths, &config)?;
    let config = config.naming(&a.paths);
    if found.css.len() + found.extended.len() + found.markup.len() == 0 {
        return Err("found no CSS and no markup to correct".into());
    }
    let mut all: Option<bool> = None;
    let mut choose = |d: &Diagnostic, f: &Fix, s: &Site| {
        if !codes.is_empty() && !codes.iter().any(|c| c == d.code) {
            return Choice::Omit;
        }
        if f.safe || a.suggested {
            return Choice::Take;
        }
        if !a.interactive {
            return Choice::Leave(SUGGESTED.into());
        }
        if all.unwrap_or_else(|| ask(d, f, s, &mut all)) {
            Choice::Take
        } else {
            Choice::Leave("you left it".into())
        }
    };
    let p = plan(&found, &config, &a.paths, &mut choose)?;
    if !a.dry_run && !p.files.is_empty() {
        guard(&p.files, a.allow_dirty)?;
        write(&p.files)?;
    }
    if a.format == Output::Json {
        say!("{:#}", to_json(&p, a.dry_run));
    } else {
        print(&p, a.dry_run);
    }
    Ok(true)
}

/// Only what git could bring back may be written.
pub fn guard(files: &[Change], allow_dirty: bool) -> Result<()> {
    let list = if allow_dirty {
        Vec::new()
    } else {
        unsaved(files)
    };
    if list.is_empty() {
        return Ok(());
    }
    let mut m = "nothing is written, because git could not bring back:".to_string();
    for (path, why) in list {
        m += &format!("\n  {path}, which {why}");
    }
    m += "\ncommit first, or look with --dry-run, or say --allow-dirty";
    Err(m)
}

/// Asks on the terminal. The end of input is a no.
fn ask(d: &Diagnostic, f: &Fix, s: &Site, all: &mut Option<bool>) -> bool {
    let mut err = stderr().lock();
    let _ = writeln!(err, "{}", d.render(&s.sources));
    for e in &f.edits {
        let old = e.span.of(&s.sources[e.source].text);
        let _ = writeln!(err, "  `{old}` becomes `{}`", e.text);
    }
    loop {
        let _ = write!(err, "correct it? [y]es, [n]o, [a]ll, [q]uit asking: ");
        let _ = err.flush();
        let mut line = String::new();
        let end = !matches!(stdin().lock().read_line(&mut line), Ok(n) if n > 0);
        match line.trim() {
            "y" | "yes" => return true,
            "n" | "no" => return false,
            "a" | "all" => *all = Some(true),
            "q" | "quit" => *all = Some(false),
            _ if end => *all = Some(false),
            _ => continue,
        }
        return *all == Some(true);
    }
}

/// Findings that count and have no correction.
fn manual(p: &Plan) -> usize {
    let s = &p.before;
    let open = |d: &&Diagnostic| d.severity > Severity::Info && d.correction(&s.sources).is_none();
    s.diagnostics.iter().filter(open).count()
}

fn print(p: &Plan, dry_run: bool) {
    for f in &p.files {
        say!("{}", f.diff());
    }
    if !p.left.is_empty() {
        say!("not corrected:");
    }
    for (i, why) in &p.left {
        let d = &p.before.diagnostics[*i];
        let at = &d.labels[0];
        let file = &p.before.sources[at.source];
        let (line, column) = ubis_syntax::locate(&file.text, at.span.start);
        say!("  {}:{line}:{column} {}: {}", file.path, d.code, d.message);
        say!("    {why}");
    }
    let made = if dry_run {
        "would correct"
    } else {
        "corrected"
    };
    say!(
        "{made} {} finding(s) in {} file(s); {} more could be, and {} have no correction",
        p.applied.len(),
        p.files.len(),
        p.left.len(),
        manual(p),
    );
}

fn to_json(p: &Plan, dry_run: bool) -> Value {
    let sources = &p.before.sources;
    let finding = |i: &usize| p.before.diagnostics[*i].to_json(sources);
    let count = |s: &Site, x| s.diagnostics.iter().filter(|d| d.severity == x).count();
    let counts = |s: &Site| {
        json!({
            "errors": count(s, Severity::Error),
            "warnings": count(s, Severity::Warning),
            "notes": count(s, Severity::Info),
        })
    };
    json!({
        "version": 1,
        "written": !dry_run && !p.files.is_empty(),
        "files": p.files.iter().map(|f| json!({
            "file": f.path, "diff": f.diff(),
        })).collect::<Vec<_>>(),
        "corrected": p.applied.iter().map(finding).collect::<Vec<_>>(),
        "left": p.left.iter().map(|(i, why)| json!({
            "finding": finding(i), "reason": why,
        })).collect::<Vec<_>>(),
        "manual": manual(p),
        "before": counts(&p.before),
        "after": counts(&p.after),
    })
}
