//! Findings, printed for people and for programs.

use clap::ValueEnum;
use serde_json::{Value, json};
use std::collections::HashMap;
use ubis_analysis::codes::CODES;
use ubis_analysis::{Confidence, Diagnostic, Label, Severity, Source};
use ubis_project::site::Site;
use ubis_syntax::LineIndex;

const DOCS: &str = "https://github.com/hexplus/ubis/blob/main/docs/diagnostics.md";

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    #[value(alias = "text")]
    Human,
    Json,
    /// For code scanning, as on GitHub
    Sarif,
}

pub fn report(d: &[Diagnostic], ignored: usize, sources: &[Source], format: Format, extra: Value) {
    match format {
        Format::Human => {
            d.iter().for_each(|d| println!("{}", d.render(sources)));
            let count = |s| d.iter().filter(|d| d.severity == s).count();
            println!(
                "{} file(s): {} error(s), {} warning(s), {} note(s){}",
                sources.len(),
                count(Severity::Error),
                count(Severity::Warning),
                count(Severity::Info),
                match ignored {
                    0 => String::new(),
                    n => format!(", {n} ignored"),
                }
            );
        }
        Format::Json => {
            let mut v = json!({
                "version": 1,
                "ignored": ignored,
                "diagnostics": d.iter().map(|d| d.to_json(sources)).collect::<Vec<_>>(),
            });
            if let (Value::Object(v), Value::Object(extra)) = (&mut v, extra) {
                v.extend(extra);
            }
            println!("{v:#}");
        }
        Format::Sarif => println!("{:#}", sarif(d, sources)),
    }
}

/// The findings in a whole project. Notes are only counted, unless asked for.
pub fn site(s: &Site, notes: bool) {
    let shown = |d: &&Diagnostic| notes || d.severity > Severity::Info;
    for d in s.diagnostics.iter().filter(shown) {
        println!("{}", d.render(&s.sources));
    }
    let count = |x| s.diagnostics.iter().filter(|d| d.severity == x).count();
    let (hidden, ignored) = (count(Severity::Info), s.ignored);
    println!(
        "{} stylesheet(s) and {} file(s) with markup: {} error(s), {} warning(s), {hidden} note(s){}{}",
        s.stylesheets,
        s.markup,
        count(Severity::Error),
        count(Severity::Warning),
        if notes || hidden == 0 {
            ""
        } else {
            " (--notes shows them)"
        },
        if ignored == 0 {
            String::new()
        } else {
            format!(", {ignored} ignored")
        },
    );
    for (why, n) in &s.skipped {
        println!("not read: {n} {why}");
    }
}

/// SARIF 2.1.0.
fn sarif(d: &[Diagnostic], sources: &[Source]) -> Value {
    let level = |s| match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "note",
    };
    let mut lines: HashMap<usize, LineIndex> = HashMap::new();
    let mut place = |l: &Label| {
        let s = &sources[l.source];
        let index = lines
            .entry(l.source)
            .or_insert_with(|| LineIndex::new(&s.text));
        let (start, end) = (
            index.locate(&s.text, l.span.start),
            index.locate(&s.text, l.span.end),
        );
        let mut v = json!({ "physicalLocation": {
            "artifactLocation": { "uri": address(&s.path) },
            "region": {
                "startLine": start.0, "startColumn": start.1,
                "endLine": end.0, "endColumn": end.1,
            },
        }});
        if !l.text.is_empty() {
            v["message"] = json!({ "text": l.text });
        }
        v
    };
    let results: Vec<Value> = d
        .iter()
        .map(|d| {
            let mut text = d.message.clone();
            for n in &d.notes {
                text += &format!("\n{n}");
            }
            if let Some(h) = &d.help {
                text += &format!("\nHelp: {h}");
            }
            let mut v = json!({
                "ruleId": d.code,
                "level": level(d.severity),
                "message": { "text": text },
                "locations": [place(&d.labels[0])],
                "properties": { "confidence": match d.confidence {
                    Confidence::Proven => "proven",
                    Confidence::Possible => "possible",
                }},
            });
            if let Some(i) = CODES.iter().position(|c| c.id == d.code) {
                v["ruleIndex"] = json!(i);
            }
            let mut related: Vec<_> = d.labels[1..]
                .iter()
                .chain(&d.more)
                .map(&mut place)
                .collect();
            // Services show a finding in the files of the repository, where
            // generated ones are not.
            if let Some(o) = &d.labels[0].origin {
                let made = v["locations"][0].take();
                let mut region = json!({ "startLine": o.line });
                if let Some(c) = o.column {
                    region["startColumn"] = json!(c);
                }
                v["locations"][0] = json!({ "physicalLocation": {
                    "artifactLocation": { "uri": address(&o.file) }, "region": region,
                }});
                related.insert(0, made);
            }
            if !related.is_empty() {
                v["relatedLocations"] = json!(related);
            }
            v
        })
        .collect();
    let rules: Vec<Value> = CODES
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "shortDescription": { "text": c.meaning },
                "helpUri": DOCS,
                "defaultConfiguration": { "level": level(c.severity) },
            })
        })
        .collect();
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": "ubis",
                "version": env!("CARGO_PKG_VERSION"),
                "informationUri": "https://github.com/hexplus/ubis",
                "rules": rules,
            }},
            "columnKind": "utf16CodeUnits",
            "results": results,
        }],
    })
}

/// A path as part of an address. Those of a project are relative.
fn address(path: &str) -> String {
    let mut out = String::new();
    if path.starts_with('/') {
        out += "file://";
    } else if path.as_bytes().get(1) == Some(&b':') {
        out += "file:///";
    }
    for (i, b) in path.bytes().enumerate() {
        let drive = b == b':' && i == 1;
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) || drive {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}
