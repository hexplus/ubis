//! `ubis doctor`

use crate::{CONFIG, Output, Result};
use clap::Args;
use serde_json::json;
use std::path::Path;
use ubis_project::doctor::{State, examine};

#[derive(Args)]
pub struct DoctorArgs {
    #[arg(long, value_enum, default_value_t = Output::Human)]
    format: Output,
}

pub fn run(a: &DoctorArgs) -> Result<bool> {
    let points = examine(Path::new(CONFIG))?;
    let name = |s: State| match s {
        State::Fine => "ok",
        State::Note => "note",
        State::Problem => "problem",
    };
    let fine = points.iter().all(|p| p.state != State::Problem);
    match a.format {
        Output::Json => {
            let list = points
                .iter()
                .map(|p| json!({ "state": name(p.state), "text": p.text, "help": p.help }));
            let list: Vec<_> = list.collect();
            println!(
                "{:#}",
                json!({ "version": 1, "fine": fine, "points": list })
            );
        }
        Output::Human => {
            println!("ubis {}", env!("CARGO_PKG_VERSION"));
            for p in &points {
                println!("{:<8} {}", name(p.state), p.text);
                if let Some(h) = &p.help {
                    println!("{:<8} help: {h}", "");
                }
            }
        }
    }
    Ok(fine)
}
