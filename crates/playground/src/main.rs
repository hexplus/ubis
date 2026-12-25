//! What runs in the browser for the playground. It reads one question from
//! standard input and writes one answer to standard output, both as JSON, so
//! that it needs neither bindings to JavaScript nor unsafe code.
//!
//! Question: `{"styles", "html", "select", "property", "state": [], "media":
//! []}`, where all but `styles` may be missing.
//! Answer: `css` is what a browser gets, or null if there are errors. `findings`
//! are diagnostics, in `styles` or in `html`, and `more` is how many are left
//! out. `explanation` is that of `ubis
//! explain --format json`, or `{"error"}`, or null if nothing was asked.

use serde_json::{Value, json};
use std::io::{Read, stdin};
use ubis_analysis::explain::{explain_in, queried_styles};
use ubis_analysis::imports::link;
use ubis_analysis::ir::build_linked;
use ubis_analysis::page::Page;
use ubis_analysis::value::trace;
use ubis_analysis::{Source, check, suppress};
use ubis_compiler::{Options, Stylesheets, check_markup, compile};
use ubis_syntax::{Environment, LineIndex, Span};

const STYLES: &str = "styles";
const HTML: &str = "html";
/// More findings than this are only counted.
const SHOWN: usize = 100;

fn main() {
    let mut text = String::new();
    let read = stdin().read_to_string(&mut text);
    let question = read.ok().and_then(|_| serde_json::from_str(&text).ok());
    println!("{}", answer(&question.unwrap_or(Value::Null)));
}

fn answer(q: &Value) -> Value {
    let text = |key: &str| q[key].as_str().unwrap_or("");
    let source = |path: &str, text: &str| Source {
        path: path.into(),
        text: text.into(),
    };
    let sources = [source(STYLES, text("styles")), source(HTML, text("html"))];
    let (styles, html) = (&sources[..1], &sources[1..]);

    // Ordinary CSS may contain what browsers skip; recipes may not.
    let extended = ["@recipe", "@tokens", "@theme"]
        .iter()
        .any(|d| styles[0].text.contains(d));
    let compiled = extended.then(|| compile(styles, &Options::default()));
    let findings = match &compiled {
        None => check::analyze(styles).diagnostics,
        Some(c) => {
            let mut found = c.diagnostics.clone();
            if c.artifacts.is_some() {
                let sheets = Stylesheets {
                    css: vec![&c.css],
                    complete: true,
                };
                let mut more = check_markup(&c.model, &c.names, &sheets, html, 1);
                suppress::apply(&mut more, html, 1, &Default::default(), false, true);
                found.extend(more);
            }
            found
        }
    };
    let css = match &compiled {
        None => Some(&styles[0].text),
        Some(c) => c.artifacts.is_some().then_some(&c.css),
    };
    // Where the author wrote what is at this place in the CSS.
    let written = LineIndex::new(&styles[0].text);
    let output = compiled
        .as_ref()
        .map(|c| (LineIndex::new(&c.css), &c.css, &c.origins));
    let place = |span: Span| {
        let own = |at: usize| format!("{STYLES}:{}", written.locate(&styles[0].text, at).0);
        match &output {
            None => own(span.start),
            Some((lines, css, origins)) => match origins.get(&span.start) {
                Some(o) => own(o.span.start),
                None => format!("output:{}", lines.locate(css, span.start).0),
            },
        }
    };
    let explanation = match css {
        Some(css) if !text("select").is_empty() && !text("property").is_empty() => {
            explain(q, css, text("html"), &place).unwrap_or_else(|e| json!({ "error": e }))
        }
        _ => Value::Null,
    };
    json!({
        "css": css,
        "extended": extended,
        "findings": findings.iter().take(SHOWN).map(|d| d.to_json(&sources)).collect::<Vec<_>>(),
        "more": findings.len().saturating_sub(SHOWN),
        "explanation": explanation,
    })
}

fn explain(
    q: &Value,
    css: &str,
    html: &str,
    place: &dyn Fn(Span) -> String,
) -> Result<Value, String> {
    let list = |key: &str| {
        let all = q[key].as_array().into_iter().flatten();
        all.filter_map(Value::as_str)
    };
    let mut property = q["property"].as_str().unwrap_or("").trim().to_string();
    if !property.starts_with("--") {
        property.make_ascii_lowercase();
    }
    // The visitor's own browser is a current one.
    let mut window = Environment::default();
    window.add_supports("all")?;
    for m in list("media") {
        window.add(m)?;
    }
    let mut page = Page::read(html).map_err(|e| format!("in the HTML, {e}"))?;
    page.select(q["select"].as_str().unwrap_or(""))?;
    let element = page.subject();
    // What is not mentioned is not the case: the page has a switch for each.
    element.quiet = true;
    element
        .states
        .extend(list("state").map(|s| (s.to_string(), true)));

    let source = Source {
        path: STYLES.into(),
        text: css.into(),
    };
    let linked = link(vec![source], &|_, _| None);
    let mut ir = build_linked(&linked, &window);
    let known = queried_styles(&ir, &page);
    if !known.is_empty() {
        for (name, value, on) in &known {
            window.add_style(name, value.as_deref(), *on);
        }
        ir = build_linked(&linked, &window);
    }
    ir.attach(&page);
    let place = |d: usize| {
        let decl = &ir.decls[d];
        match ir.rule_of(decl).element {
            Some(e) => format!("{HTML}:{}", page.line(e)),
            None => place(decl.span),
        }
    };
    let mut v = explain_in(&ir, page.clone(), &property).to_json(&ir, &property, &place);
    v["value"] = trace(&ir, &page, &property).to_json(&ir, &page, &place);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(styles: &str, html: &str, select: &str, property: &str, state: &[&str]) -> Value {
        answer(&json!({
            "styles": styles, "html": html, "select": select, "property": property, "state": state,
        }))
    }
    fn first(a: &Value) -> (&str, &str, &str) {
        let c = &a["explanation"]["candidates"][0];
        let text = |key: &str| c[key].as_str().unwrap_or("?");
        (text("role"), text("value"), text("source"))
    }

    #[test]
    fn ordinary_css() {
        let css = ".a { top: 1px }\n.b { top: 2px }\n.a:hover { top: 3px }";
        let html = "<main><p class=\"b a\">x</p></main>";
        let a = ask(css, html, ".a", "top", &[]);
        assert_eq!(a["css"], css);
        assert_eq!(first(&a), ("wins", "2px", "styles:2"));
        let a = ask(css, html, ".a", "TOP", &["hover"]);
        assert_eq!(first(&a), ("wins", "3px", "styles:3"));
    }

    #[test]
    fn recipes() {
        let css =
            "@recipe a {\n@axis tone(x, danger) default(x);\n@variant tone(danger) {\ntop: 0 } }";
        let html = "<main><p class=\"a danger\">x</p><p class=\"a dnager\">x</p></main>";
        let a = ask(css, html, ".danger", "top", &[]);
        assert_eq!(first(&a), ("wins", "0", "styles:4"));
        assert_eq!(a["findings"][0]["code"], "UB4002");
        assert_eq!(a["findings"][0]["locations"][0]["file"], "html");
    }

    #[test]
    fn mistakes_are_answers() {
        let a = ask("@recipe a { colr red; }", "<p>x</p>", "p", "top", &[]);
        assert_eq!((&a["css"], &a["explanation"]), (&Value::Null, &Value::Null));
        assert_eq!(a["findings"][0]["severity"], "error");
        for (html, select) in [
            ("<p>", "p"),
            ("<p>x</p>", "b"),
            ("<p>x</p>", ">>"),
            ("", "p"),
        ] {
            let a = ask(".a { top: 0 }", html, select, "top", &[]);
            assert!(a["explanation"]["error"].is_string(), "{html} {select}");
        }
        for odd in [Value::Null, json!([]), json!({ "styles": 1, "media": 2 })] {
            assert!(answer(&odd)["findings"].is_array());
        }
    }
}
