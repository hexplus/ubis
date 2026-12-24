//! `ubis verify`

use crate::{CONFIG, Output, Result, everything, written};
use clap::Args;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use ubis_analysis::Source;
use ubis_analysis::same::{At, Difference};
use ubis_project::Config;
use ubis_project::verify::{Answer, Compared, Verified, pair, since};
use ubis_syntax::locate;

/// Differences that are printed for each file.
const MOST: usize = 30;

#[derive(Args)]
pub struct VerifyArgs {
    /// The old and the new stylesheet. With --since: files or directories, or
    /// everything here if there are none
    #[arg(value_name = "OLD NEW")]
    paths: Vec<PathBuf>,
    /// Compare with where this branch, tag or commit and the present one part
    #[arg(long, value_name = "COMMIT")]
    since: Option<String>,
    #[arg(long, value_enum, default_value_t = Output::Human)]
    format: Output,
}

pub fn run(a: &VerifyArgs) -> Result<bool> {
    let v = match (&a.since, &a.paths[..]) {
        (Some(commit), paths) => {
            let config = Config::load(Path::new(CONFIG))?;
            let here = [PathBuf::from(".")];
            let paths = if paths.is_empty() { &here[..] } else { paths };
            let now = everything(paths, &config)?;
            since(paths, written(&config).as_slice(), commit, now)?
        }
        (None, [old, new]) => pair(old, new)?,
        _ => return Err("name the old and the new stylesheet, or a commit with --since".into()),
    };
    match a.format {
        Output::Json => println!("{:#}", to_json(&v)),
        Output::Human => print(&v),
    }
    Ok(v.same())
}

fn place(sources: &[Source], at: At) -> (String, usize, usize) {
    let s = &sources[at.source];
    let (line, column) = locate(&s.text, at.span.start);
    (s.path.clone(), line, column)
}

fn shown(sources: &[Source], at: At) -> String {
    let (file, line, column) = place(sources, at);
    format!("{file}:{line}:{column}")
}

fn print(v: &Verified) {
    for f in &v.files {
        match &f.answer {
            Answer::Same => println!("same: {}", f.path),
            Answer::Unclear(why) => println!("not decided: {}\n  {why}", f.path),
            Answer::Differences(l) => {
                println!("not proven: {}", f.path);
                for d in l.iter().take(MOST) {
                    difference(f, d);
                }
                if l.len() > MOST {
                    println!("  … and {} more; --format json has all", l.len() - MOST);
                }
            }
        }
    }
    if !v.others.is_empty() {
        println!("changed and not compared, as only stylesheets are:");
        v.others.iter().for_each(|p| println!("  {p}"));
    }
    let same = v.files.iter().filter(|f| matches!(f.answer, Answer::Same));
    let same = same.count();
    match (v.files.len(), v.same()) {
        (0, _) => println!("no stylesheet changed"),
        (_, true) => println!("these stylesheets give every element the same styles as before"),
        (n, false) => println!("{same} of {n} stylesheets are proven to be the same"),
    }
}

fn difference(f: &Compared, d: &Difference) {
    match d {
        Difference::Gone { at, what } => {
            println!("  only before  {}  {what}", shown(&f.old, *at));
        }
        Difference::New { at, what } => {
            println!("  only after   {}  {what}", shown(&f.new, *at));
        }
        Difference::Order {
            first,
            second,
            certain,
        } => {
            let may = if *certain { "" } else { "perhaps " };
            println!(
                "  other order  these can be on one element, where {may}the last one wins now:"
            );
            for (at, what) in [first, second] {
                println!("    {}  {what}", shown(&f.new, *at));
            }
        }
        Difference::Layers { old, new } => {
            println!("  other layers {old}\n    became     {new}");
        }
    }
}

fn to_json(v: &Verified) -> Value {
    let at = |sources: &[Source], at: At, what: &str| {
        let (file, line, column) = place(sources, at);
        json!({ "file": file, "line": line, "column": column, "text": what })
    };
    let difference = |f: &Compared, d: &Difference| match d {
        Difference::Gone { at: p, what } => json!({ "kind": "gone", "old": at(&f.old, *p, what) }),
        Difference::New { at: p, what } => json!({ "kind": "new", "new": at(&f.new, *p, what) }),
        Difference::Order {
            first,
            second,
            certain,
        } => json!({
            "kind": "order",
            "certain": certain,
            "first": at(&f.new, first.0, &first.1),
            "second": at(&f.new, second.0, &second.1),
        }),
        Difference::Layers { old, new } => json!({ "kind": "layers", "old": old, "new": new }),
    };
    let file = |f: &Compared| {
        let (answer, list, reason) = match &f.answer {
            Answer::Same => ("same", Vec::new(), None),
            Answer::Unclear(why) => ("undecided", Vec::new(), Some(why)),
            Answer::Differences(l) => (
                "notProven",
                l.iter().map(|d| difference(f, d)).collect(),
                None,
            ),
        };
        json!({ "file": f.path, "answer": answer, "reason": reason, "differences": list })
    };
    json!({
        "version": 1,
        "same": v.same(),
        "files": v.files.iter().map(file).collect::<Vec<_>>(),
        "notCompared": v.others,
    })
}
