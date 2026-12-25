//! Test support: answers kernel questions over stdin/stdout so that the
//! browser tests can compare them with what browsers do.
//!
//! Input: a JSON array of `{"a": selector, "b": selector}`,
//! `{"css": stylesheet}`, `{"html": document}`, `{"page": document, "ask":
//! [selector]}`, `{"page": document, "select": selector, "files": {name: css},
//! "properties": [name], …}`, `{"old": stylesheet, "new": stylesheet}`,
//! `{"judge": stylesheet}` or `{"ubis": stylesheet, "scripts": {path: text}}`.
//! Output: a JSON array of answers.

use serde_json::{Value, json};
use std::cmp::Ordering;
use std::io::{Read, stdin};
use ubis_analysis::explain::{Applies, explain_in, queried_styles};
use ubis_analysis::imports::link;
use ubis_analysis::ir::{build, build_linked};
use ubis_analysis::page::Page;
use ubis_analysis::same::differences;
use ubis_analysis::validity;
use ubis_analysis::{Confidence, Diagnostic, Severity, Source};
use ubis_cascade::selector::{Witness, intersect};
use ubis_compiler::{Options, Prune, compile};
use ubis_optimizer::optimize;
use ubis_syntax::{Environment, LineIndex, parse, selector::parse_list};

fn main() {
    let mut text = String::new();
    stdin().read_to_string(&mut text).expect("stdin");
    let Value::Array(questions) = serde_json::from_str(&text).expect("json") else {
        panic!("expected an array")
    };
    println!("{}", Value::Array(questions.iter().map(answer).collect()));
}

/// What every selector is for every element, or what `explain` says.
fn page(q: &Value, html: &str) -> Value {
    let list = |v: &Value| -> Vec<String> {
        let all = v.as_array().into_iter().flatten();
        all.filter_map(|x| x.as_str().map(str::to_string)).collect()
    };
    let mut page = match Page::read(html) {
        Ok(p) => p,
        Err(e) => return json!({ "error": e }),
    };
    if let Some(l) = q["lang"].as_str() {
        page.speak(l);
    }
    let Some(files) = q["files"].as_object() else {
        let count = page.elements().count();
        let answers = list(&q["ask"]).into_iter().map(|s| {
            let selector = parse_list(&s, None).expect("selector");
            let of = |i| page.matches(&selector[0], i).as_str();
            (0..count).map(of).collect::<Vec<_>>()
        });
        return json!({ "matches": answers.collect::<Vec<_>>() });
    };
    page.select(q["select"].as_str().expect("select"))
        .expect("one");
    let mut window = Environment::default();
    for (key, add) in [
        ("media", Environment::add as fn(&mut _, &str) -> _),
        ("container", Environment::add_container),
        ("supports", Environment::add_supports),
    ] {
        for text in list(&q[key]) {
            add(&mut window, &text).expect(key);
        }
    }
    let read = |_: &str, url: &str| {
        Some(Source {
            path: url.into(),
            text: files.get(url)?.as_str()?.into(),
        })
    };
    let roots = list(&q["roots"]);
    let linked = link(roots.iter().filter_map(|r| read("", r)).collect(), &read);
    let mut ir = build_linked(&linked, &window);
    for (name, value, on) in queried_styles(&ir, &page) {
        window.add_style(&name, value.as_deref(), on);
    }
    ir = build_linked(&linked, &window);
    let answers = list(&q["properties"]).into_iter().map(|p| {
        let e = explain_in(&ir, page.clone(), &p);
        let live = e.candidates.iter().filter(|c| c.applies != Applies::Never);
        let until = e.default_winner.map_or(usize::MAX, |w| w + 1);
        let values: Vec<_> = live.take(until).map(|c| &ir.decls[c.decl].value).collect();
        json!({ "answer": e.answer().as_str(), "values": values, "certain": e.default_winner.is_some() })
    });
    Value::Array(answers.collect())
}

fn answer(q: &Value) -> Value {
    if let Some(html) = q["page"].as_str() {
        return page(q, html);
    }
    if let (Some(old), Some(new)) = (q["old"].as_str(), q["new"].as_str()) {
        let one = |text: &str| {
            let source = Source {
                path: "x.css".into(),
                text: text.into(),
            };
            link(vec![source], &|_, _| None)
        };
        let found = differences(&one(old), &one(new));
        return json!({ "same": found.is_ok_and(|l| l.is_empty()) });
    }
    if let Some(css) = q["css"].as_str() {
        let o = optimize(css);
        return json!({ "css": o.css, "rewrites": o.records.len(), "rejected": o.rejected.is_some() });
    }
    if let Some(css) = q["judge"].as_str() {
        let mut found = Vec::new();
        validity::check(0, css, &parse(css), &[], &mut found);
        let line = LineIndex::new(css);
        let show = |d: &Diagnostic| {
            let lines = d.labels.iter().map(|l| line.locate(css, l.span.start).0);
            json!({
                "code": d.code, "lines": lines.collect::<Vec<_>>(), "message": d.message, "notes": d.notes,
                "sure": d.confidence == Confidence::Proven, "planned": d.severity == Severity::Info,
            })
        };
        return json!(found.iter().map(show).collect::<Vec<_>>());
    }
    if let Some(html) = q["html"].as_str() {
        return match Page::read(html) {
            Ok(page) => {
                let all = page
                    .elements()
                    .map(|(depth, e, text)| json!([depth, e.tag, e.attrs, e.unclear, text]));
                json!({ "elements": all.collect::<Vec<_>>() })
            }
            Err(e) => json!({ "error": e }),
        };
    }
    if let (Some(css), Some(scripts)) = (q["ubis"].as_str(), q["scripts"].as_object()) {
        let source = |path: &str, text: &str| Source {
            path: path.into(),
            text: text.into(),
        };
        let files = scripts
            .iter()
            .map(|(p, t)| source(p, t.as_str().unwrap_or("")));
        let options = Options {
            prune: Some(Prune {
                files: files.collect(),
                keep: Vec::new(),
            }),
            ..Options::default()
        };
        let pruned = compile(&[source("a.ubis.css", css)], &options).pruned;
        let pruned = pruned.expect("asked for");
        let values: Vec<_> = pruned.values.iter().map(|v| &v.2).collect();
        return json!({ "values": values, "recipes": pruned.recipes.len(), "kept": pruned.kept.len() });
    }
    let (a, b) = (q["a"].as_str().expect("a"), q["b"].as_str().expect("b"));
    let (Ok(x), Ok(y)) = (parse_list(a, None), parse_list(b, None)) else {
        return json!({ "result": "unparsed" });
    };
    let hit = intersect(&x[0], &y[0]);
    // Who wins when `a` is written first and both apply.
    let src = format!("{a}{{color:red}}{b}{{color:blue}}");
    let ir = build(&[(&src, &parse(&src))]);
    let winner = ir
        .compete(&ir.decls[0], &ir.decls[1])
        .winner
        .map(|w| match w.0 {
            Ordering::Greater => "a",
            _ => "b",
        });
    json!({
        "result": hit.result.as_str(),
        "witness": hit.witness.as_ref().map(chain),
        "winner": winner,
    })
}

fn chain(w: &Witness) -> Value {
    w.chain
        .iter()
        .map(|e| {
            json!({
                "tag": e.tag, "id": e.id, "classes": e.classes, "attrs": e.attrs,
                "states": e.states,
            })
        })
        .collect()
}
