//! Runs the built binary the way a user would.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn write(&self, path: &str, text: &str) {
        let p = self.0.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }
    fn run(&self, args: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ubis"))
            .args(args.split_whitespace())
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &str) -> String {
        let o = self.run(args);
        let text = String::from_utf8(o.stdout).unwrap();
        assert!(
            o.status.success(),
            "{args}\n{text}\n{}",
            String::from_utf8_lossy(&o.stderr)
        );
        text
    }
    fn code(&self, args: &str) -> i32 {
        self.run(args).status.code().unwrap()
    }
}

#[test]
fn init_compile_explain() {
    let d = Dir::new("init");
    d.ok("init");
    assert_eq!(d.code("init"), 2, "must not overwrite");
    d.ok("check --strict");
    d.ok("compile");
    let first = d.read("generated/ubis.css");
    d.ok("compile");
    assert_eq!(d.read("generated/ubis.css"), first);
    let m: serde_json::Value =
        serde_json::from_str(&d.read("generated/ubis.manifest.json")).unwrap();
    assert_eq!(m["recipes"]["button"]["axes"]["tone"]["default"], "primary");
    let map: serde_json::Value = serde_json::from_str(&d.read("generated/ubis.css.map")).unwrap();
    assert_eq!(map["sources"][0], "../styles/button.ubis.css");
    let e = d.ok("explain --recipe button --variant size=lg --property padding-left --format json");
    let e: serde_json::Value = serde_json::from_str(&e).unwrap();
    assert_eq!(e["candidates"][0]["role"], "wins");
    assert_eq!(e["candidates"][0]["value"], "var(--space-4) var(--space-6)");
    assert_eq!(
        d.code("explain --recipe button --variant size=xl --property color"),
        2
    );
}

#[test]
fn explain_leaves_out_other_elements() {
    let d = Dir::new("explain");
    d.write(
        "a.ubis.css",
        "@recipe a { top: 1px } @recipe b { @compose a; top: 2px } \
         @recipe c { top: 3px; @slot s { top: 4px } } .plain { top: 5px }",
    );
    let e = d.ok("explain --input a.ubis.css --recipe b --property top --format json");
    let e: serde_json::Value = serde_json::from_str(&e).unwrap();
    let values: Vec<_> = e["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["value"].as_str().unwrap(), c["role"].as_str().unwrap()))
        .collect();
    assert_eq!(
        values,
        [
            ("5px", "wins when it applies"),
            ("2px", "wins"),
            ("1px", "overridden")
        ]
    );
}

#[test]
fn explain_follows_variants_into_slots() {
    let d = Dir::new("explain-slot");
    d.write(
        "a.ubis.css",
        "@recipe card { @axis d(cozy, tight) default(cozy); top: 9px; \
           @slot head { top: 1px } @slot body { top: 8px } \
           @variant d(cozy) { @slot head { top: 2px } } \
           @variant d(tight) { @slot head { top: 3px } } } \
         @recipe panel { @compose card; }",
    );
    let explain = |rest: &str| {
        let args = format!("explain --input a.ubis.css --property top --format json {rest}");
        let e: serde_json::Value = serde_json::from_str(&d.ok(&args)).unwrap();
        let rows = e["candidates"].as_array().unwrap().clone();
        let mut out = Vec::new();
        for r in rows {
            assert!(r["selector"].as_str().unwrap().starts_with(".card__head"));
            out.push(format!("{} {}", r["value"], r["role"]).replace('"', ""));
        }
        out
    };
    let (cozy, tight) = ("2px wins", "3px wins");
    let base = "1px overridden".to_string();
    for recipe in ["card", "panel"] {
        let got = explain(&format!("--recipe {recipe} --slot head"));
        assert_eq!(
            got,
            [cozy.to_string(), base.clone(), "3px cannot apply".into()]
        );
        let got = explain(&format!("--recipe {recipe} --slot head --variant d=tight"));
        assert_eq!(
            got,
            [tight.to_string(), base.clone(), "2px cannot apply".into()]
        );
    }
    assert_eq!(
        d.code("explain --input a.ubis.css --recipe card --slot nope --property top"),
        2
    );
}

#[test]
fn failing_builds_keep_the_last_output() {
    let d = Dir::new("failing");
    d.write("a.ubis.css", "@recipe a { top: 0 }");
    d.ok("compile --input a.ubis.css --out-dir out");
    let good = d.read("out/ubis.css");
    d.write("a.ubis.css", "@recipe a { @compose nope; }");
    assert_eq!(d.code("compile --input a.ubis.css --out-dir out"), 1);
    d.write("a.ubis.css", "@recipe a { @axis t(x); }");
    assert_eq!(
        d.code("compile --input a.ubis.css --out-dir out --strict"),
        1
    );
    assert_eq!(d.read("out/ubis.css"), good);
}

#[test]
fn check_reads_markup_from_the_config() {
    let d = Dir::new("markup");
    d.ok("init");
    d.write(
        "src/a.tsx",
        "export default () => <button className=\"button lg\">x</button>;",
    );
    d.write(
        "src/node_modules/x/b.html",
        "<b class='button primary danger'>",
    );
    d.ok("check --strict --markup src");
    d.write("src/b.html", "\n<b class='button primary danger'>");
    assert_eq!(d.code("check --markup src"), 1);
    d.write(
        "ubis.config.json",
        r#"{"input":["styles"],"markup":["src"]}"#,
    );
    let o = d.run("check --format json");
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["diagnostics"][0]["code"], "UB4001");
    assert_eq!(v["diagnostics"][0]["locations"][0]["file"], "src/b.html");
    assert_eq!(v["diagnostics"][0]["locations"][0]["line"], 2);
    d.ok("compile"); // markup is not a build input
}

#[test]
fn urls_follow_the_output() {
    let d = Dir::new("urls");
    d.write(
        "src/styles/a.ubis.css",
        "@recipe a { background: url(img/x.png) }",
    );
    d.ok("compile --input src --out-dir dist/css");
    assert!(
        d.read("dist/css/ubis.css")
            .contains("url(\"../../src/styles/img/x.png\")")
    );
}

#[test]
fn analyze_reports_without_modifying() {
    let d = Dir::new("analyze");
    let css = ".a{color:red}\n.b{color:blue}\n.a{color:red}\n";
    d.write("site/x.css", css);
    let v: serde_json::Value = serde_json::from_str(&d.ok("analyze site --format json")).unwrap();
    assert_eq!(v["diagnostics"][0]["code"], "UB3001");
    assert_eq!(v["orderDependentRulePairs"]["proven"], 2);
    assert_eq!(d.code("analyze site --strict"), 1);
    assert_eq!(d.code("analyze missing"), 2);
    assert_eq!(d.read("site/x.css"), css);
    assert_eq!(fs::read_dir(d.0.join("site")).unwrap().count(), 1);
}

#[test]
fn optimize_never_overwrites_its_input() {
    let d = Dir::new("optimize");
    let css = ".a{color:red}.b{color:blue}.a{color:red}";
    d.write("x.css", css);
    let v: serde_json::Value =
        serde_json::from_str(&d.ok("optimize --input x.css --dry-run --format json")).unwrap();
    assert_eq!(v["rewrites"][0]["rule"], "OPT001");
    assert_eq!(d.code("optimize --input x.css"), 2);
    assert_eq!(d.code("optimize --input x.css --out ./x.css"), 2);
    assert_eq!(d.read("x.css"), css);
    d.ok("optimize --input x.css --out y.css");
    assert_eq!(d.read("y.css"), ".b{color:blue}.a{color:red}");
}

#[test]
fn compile_never_overwrites_its_input() {
    let d = Dir::new("overwrite");
    let css = "@recipe a { top: 0 }";
    // Every output name, and other spellings of the same directory.
    for (name, out) in [
        ("ubis.css", "x"),
        ("ubis.css", "./y/../x"),
        ("recipes.js", "x"),
        ("recipes.d.ts", "x"),
        ("ubis.css.map", "x"),
        ("ubis.manifest.json", "x"),
    ] {
        let _ = fs::remove_dir_all(d.0.join("x"));
        fs::create_dir_all(d.0.join("y")).unwrap();
        d.write(&format!("x/{name}"), css);
        let o = d.run(&format!("compile --input x/{name} --out-dir {out}"));
        assert_eq!(o.status.code(), Some(2), "{name}");
        assert!(String::from_utf8_lossy(&o.stderr).contains("would overwrite"));
        assert_eq!(d.read(&format!("x/{name}")), css);
        let left = fs::read_dir(d.0.join("x")).unwrap().count();
        assert_eq!(left, 1, "{name}: nothing else may be written");
    }
    // Next to its input is fine.
    d.write("z/a.ubis.css", css);
    d.ok("compile --input z --out-dir z");
    d.ok("compile --input z --out-dir z");
}

#[test]
fn strict_check_accepts_classes_of_linked_stylesheets() {
    let d = Dir::new("linked");
    d.ok("init");
    d.write("web/site.css", ".ranger { letter-spacing: 1px }");
    d.write(
        "web/a.html",
        "<link rel=\"stylesheet\" href=\"site.css\">\n<b class=\"button ranger\">x</b>",
    );
    let text = d.ok("check --strict --markup web");
    assert!(text.contains("info[UB4002] (possible)"), "{text}");
    d.write("web/b.html", "<b class=\"button size:huge\">x</b>");
    assert_eq!(d.code("check --strict --markup web"), 1);
}

#[test]
fn listed_stylesheets_make_misspellings_fail_a_strict_check() {
    let d = Dir::new("external");
    d.ok("init");
    d.write("web/css/site.css", ".ranger { letter-spacing: 1px }");
    d.write("web/a.html", "<b class=\"button ranger\">x</b>");
    d.ok("check --strict --markup web --external-css web/css");
    d.write("web/b.html", "<b class=\"button dnager\">x</b>");
    d.ok("check --strict --markup web");
    d.ok("check --markup web --external-css web/css");
    let strict = "check --strict --markup web --external-css web/css/site.css";
    let o = d.run(strict);
    assert_eq!(o.status.code(), Some(1));
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("did you mean `danger`?") && !text.contains("`ranger`"));

    let config = |external: &str| {
        let text = format!(r#"{{"input":["styles"],"markup":["web"],"externalCss":{external}}}"#);
        d.write("ubis.config.json", &text);
    };
    config(r#"["web/css"]"#);
    assert_eq!(d.code("check --strict"), 1);
    d.write("web/b.html", "<b class=\"button danger\">x</b>");
    d.ok("check --strict");
    // An empty list means there are none; a missing file is a mistake.
    config("[]");
    assert_eq!(d.code("check --strict"), 1);
    config(r#"["web/nope.css"]"#);
    assert_eq!(d.code("check"), 2);
}

/// Stops the process however the test ends.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn watch_notices_sources_and_settings() {
    let d = Dir::new("watch");
    let config = |namespace: &str| {
        d.write(
            "ubis.config.json",
            &format!(r#"{{"input":["styles"],"outDir":"out","namespace":"{namespace}"}}"#),
        )
    };
    d.write("styles/a.ubis.css", "@recipe button { top: 0 }");
    config("first");
    let errors = fs::File::create(d.0.join("errors.txt")).unwrap();
    let _running = Running(
        Command::new(env!("CARGO_BIN_EXE_ubis"))
            .arg("watch")
            .current_dir(&d.0)
            .stdout(Stdio::null())
            .stderr(errors)
            .spawn()
            .unwrap(),
    );
    let wait = |path: &str, what: &str| {
        let start = Instant::now();
        while !fs::read_to_string(d.0.join(path)).is_ok_and(|t| t.contains(what)) {
            assert!(start.elapsed() < Duration::from_secs(20), "no `{what}`");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait("out/ubis.css", ".first-button");
    // Only the configuration changes.
    config("second");
    wait("out/ubis.css", ".second-button");
    assert!(!d.read("out/ubis.css").contains("first"));
    d.write("styles/a.ubis.css", "@recipe button { top: 7px }");
    wait("out/ubis.css", "7px");
    // A mistake is reported, and watching goes on.
    config("Not Valid");
    wait("errors.txt", "kebab-case");
    config("third");
    wait("out/ubis.css", ".third-button");
}

#[test]
fn imports_are_followed_within_the_project() {
    let d = Dir::new("imports");
    d.write("shared/base.ubis.css", "@recipe base { top: 0 }");
    d.write(
        "styles/a.ubis.css",
        "@import '../shared/base.ubis.css'; @recipe a { @compose base; left: 0 }",
    );
    let out = d.ok("compile --input styles --format json");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v["inputs"],
        serde_json::json!(["shared/base.ubis.css", "styles/a.ubis.css"])
    );
    assert!(d.read("generated/ubis.css").starts_with(".base"));

    // Outside of the project only if the input says so.
    d.write("app/a.ubis.css", "@import '../shared/base.ubis.css';");
    let app = d.0.join("app");
    let run = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_ubis"))
            .args(["check", "--input", "a.ubis.css"])
            .args(args)
            .current_dir(&app)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    };
    assert!(run(&[]).contains("UB1111"));
    assert!(run(&["--input", "../shared"]).contains("0 error(s)"));
}

#[test]
fn pruning_and_splitting() {
    let d = Dir::new("prune");
    d.write(
        "styles/a.ubis.css",
        "@recipe btn { @axis tone(plain, danger) default(plain); top: 0; @variant tone(danger) { top: 1px } } \
         @recipe card { top: 0 } @recipe gone { top: 0 }",
    );
    d.write("src/x.html", "<b class='btn'></b><b class='card'></b>");
    assert_eq!(d.code("compile --input styles --prune"), 2, "needs markup");
    assert_eq!(d.code("compile --input styles --split"), 2, "needs a layer");
    let config = |more: &str| {
        let text = format!(
            "{{ \"input\": [\"styles\"], \"outDir\": \"src/generated\", \"markup\": [\"src\"], \
             \"layer\": \"ui\"{more} }}"
        );
        d.write("ubis.config.json", &text);
    };
    config(", \"prune\": true, \"split\": true");
    // Twice: the output lies in the markup, and must not count as usage.
    for _ in 0..2 {
        let v = d.ok("compile --format json");
        let v: serde_json::Value = serde_json::from_str(&v).unwrap();
        assert_eq!(v["pruned"]["recipes"], serde_json::json!(["gone"]));
        assert_eq!(v["pruned"]["variants"][0]["value"], "danger");
    }
    assert!(!d.read("src/generated/recipes/btn.css").contains("1px"));
    assert_eq!(
        d.read("src/generated/recipes/card.js"),
        "import \"./card.css\";\n"
    );
    let map: serde_json::Value =
        serde_json::from_str(&d.read("src/generated/recipes/btn.css.map")).unwrap();
    assert_eq!(map["sources"][0], "../../../styles/a.ubis.css");
    assert!(
        d.ok("compile")
            .contains("left out 1 unused recipe(s) and 1 unused variant(s)")
    );

    d.write("src/y.js", "e.classList.add(x)");
    assert!(d.ok("compile").contains("kept everything: src/y.js:1"));
    assert!(d.read("src/generated/recipes/gone.css").contains(".gone"));

    config(", \"prune\": true, \"keep\": [\"btn dnager\"]");
    assert_eq!(d.code("compile"), 2);

    // What an earlier build wrote goes away; what somebody else wrote stays.
    d.write("src/generated/recipes/mine.css", "");
    config("");
    d.ok("compile");
    let left: Vec<_> = fs::read_dir(d.0.join("src/generated/recipes"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["mine.css"]);
    assert!(d.read("src/generated/ubis.css").contains(".gone"));
}

#[test]
fn explaining_ordinary_css() {
    let d = Dir::new("explain-css");
    d.write(
        "a.css",
        "@scope (.x) { .btn { color: tan } } .btn { color: red } .sheet { color: blue }",
    );
    let text = d.ok("explain --css a.css --class btn --property color");
    assert!(!text.contains("blue"), "{text}");
    assert!(text.contains("not shown: 1 rule(s)"), "{text}");
    assert!(text.contains("below the one above by `@scope`"), "{text}");
    // Two scopes: which is nearer depends on the document.
    d.write(
        "b.css",
        "@layer { .btn { color: red } } @media print { @layer p { .btn { color: tan } } }",
    );
    let text = d.ok("explain --css b.css --class btn --property color");
    assert!(text.contains("undecided"), "{text}");
}

#[test]
fn explaining_one_whole_element() {
    let d = Dir::new("explain-exact");
    d.write(
        "a.css",
        "[hidden] { display: none } .btn.on { display: grid } .bar > .btn { display: flex } \
         .btn:hover { opacity: 0.9 } .btn, { opacity: 0 } @import 'x'; [*|q] { order: 1 }",
    );
    let ask = |rest: &str| {
        let text = d.ok(&format!(
            "explain --css a.css --class btn {rest} --format json"
        ));
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["answer"].as_str().unwrap().to_string()
    };
    assert_eq!(ask("--property display"), "depends");
    assert_eq!(ask("--property display --exact"), "depends");
    let inside = "--property display --exact --parent";
    assert_eq!(ask(&format!("{inside} div.bar")), "wins");
    assert_eq!(
        ask(&format!("{inside} div[data-x=y] --parent nav.bar")),
        "unset"
    );
    assert_eq!(ask("--property opacity --exact"), "depends");
    assert_eq!(ask("--property order"), "undecided");

    let text = d.ok("explain --css a.css --class btn --property display");
    assert!(
        text.contains("if none of these applies, nothing sets `display`"),
        "{text}"
    );
    assert!(
        text.contains("--html (or --exact and --parent), --state"),
        "{text}"
    );
    // This `@import` comes too late, and browsers ignore it.
    assert!(!text.contains("not loaded"), "{text}");
    let text = d.ok("explain --css a.css --class btn --property order");
    assert!(text.contains("a.css:1: [*|q]"), "{text}");
    let text = d.ok("explain --css a.css --class btn --property color");
    assert!(
        text.contains("it is inherited, or the browser's default"),
        "{text}"
    );
    d.write("b.css", "@import 'x'; .btn { color: red }");
    let text = d.ok("explain --css b.css --class btn --property color");
    assert!(text.contains("1 @import(s) not loaded"), "{text}");
    for bad in ["a>b", "a,b", ":hovr", "p::before", "[x^=y]", "}"] {
        let args = format!("explain --css a.css --property color --parent {bad}");
        assert_eq!(d.code(&args), 2, "{bad}");
    }
}

#[test]
fn explaining_an_element_of_a_page() {
    let d = Dir::new("explain-page");
    d.write(
        "a.css",
        ".item { color: red } .item + .item { color: tan } .list:has(:checked) .item { color: blue } \
         .item:last-child { top: 1px } \
         @container (width > 300px) { .item { left: 1px } } \
         @supports (display: grid) { .item { right: 1px } } \
         @scope (.list) { @scope (.item) { b { top: 2px } } }",
    );
    let item = |class: &str, inner: &str| format!("<li class='item {class}'>{inner}</li>");
    let page = format!(
        "<!doctype html><html><body><ul class='list'>{}{}</ul></body></html>",
        item("one", "<input id='box' type='checkbox'>"),
        item("two", "<b>x</b>"),
    );
    d.write("page.html", &page);
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ubis"))
            .args(["explain", "--css", "a.css", "--html", "page.html"])
            .args(args)
            .current_dir(&d.0)
            .output()
            .unwrap()
    };
    let ask = |select: &str, property: &str, more: &[&str]| {
        let mut args = vec![
            "--select",
            select,
            "--property",
            property,
            "--format",
            "json",
        ];
        args.extend(more);
        let out = run(&args);
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let first = v["candidates"][0]["value"].as_str().unwrap_or("");
        match v["answer"].as_str().unwrap() {
            "wins" => format!("wins {first}"),
            other => other.to_string(),
        }
    };
    assert_eq!(ask(".one", "color", &[]), "depends");
    let off = ["--state", "#box:not(:checked)"];
    assert_eq!(ask(".one", "color", &off), "wins red");
    assert_eq!(ask(".two", "color", &off), "wins tan");
    assert_eq!(
        ask(".two", "color", &["--state", "#box:checked"]),
        "wins blue"
    );
    assert_eq!(ask("#box", "color", &["--state", "checked"]), "unset");
    assert_eq!(ask(".one", "top", &[]), "unset");
    assert_eq!(ask("li:nth-child(2)", "top", &[]), "wins 1px");
    assert_eq!(ask("b", "top", &[]), "wins 2px");
    for (option, value, want) in [
        ("--container", "width: 400px", "wins 1px"),
        ("--container", "width: 200px", "unset"),
        ("--container", "none", "unset"),
        ("--container", "side width: 400px", "depends"),
    ] {
        assert_eq!(ask(".one", "left", &[option, value]), want, "{value}");
    }
    assert_eq!(ask(".one", "right", &[]), "depends");
    assert_eq!(ask(".one", "right", &["--supports", "all"]), "wins 1px");
    let not = ["--supports", "not display: grid"];
    assert_eq!(ask(".one", "right", &not), "unset");

    let fails = |args: &[&str], what: &str| {
        let out = run(args);
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(
            out.status.code() == Some(2) && text.contains(what),
            "{args:?}: {text}"
        );
    };
    let color = ["--property", "color", "--select"];
    fails(&[&color[..], &[".item"]].concat(), "2 elements match");
    fails(&[&color[..], &[".none"]].concat(), "no element");
    fails(
        &[&color[..], &[".one", "--state", "#nobody:checked"]].concat(),
        "no element",
    );
    fails(
        &[&color[..], &[".one", "--class", "x"]].concat(),
        "cannot be used with",
    );
    fails(
        &[&color[..], &[".one", "--container", "size: 1px"]].concat(),
        "not one of",
    );
    fails(
        &[&color[..], &[".one", "--supports", "grid"]].concat(),
        "expected something like",
    );
    d.write("page.html", "<ul>\n<li>a\n<li>b</ul>");
    fails(
        &[&color[..], &["ul"]].concat(),
        "page.html: line 3: browsers end `<li>`",
    );
}

#[test]
fn explaining_with_imports_and_what_the_browser_knows() {
    let d = Dir::new("explain-imports");
    d.write("css/main.css", "@import 'parts/a.css' layer(base); @import url(https://x.test/b.css) layer(web); .b { top: 1px }");
    d.write(
        "css/parts/a.css",
        "@import '../c.css?v=1'; .b { left: 1px }",
    );
    d.write("css/c.css", ".b { color: red } .b:open { color: tan } :lang(de) .b { order: 1 } [dir] .b:dir(rtl) { order: 2 }");
    d.write(
        "css/style.css",
        "@container style(--tone: loud) { .b { order: 3 } }",
    );
    d.write(
        "p.html",
        "<html><head></head><body dir=rtl><details class=b open style='x'></details></body></html>",
    );
    let ask = |rest: &str| {
        let page = "--html p.html --select .b --format json";
        let v: serde_json::Value =
            serde_json::from_str(&d.ok(&format!("explain {page} {rest}"))).unwrap();
        let first = &v["candidates"][0];
        (
            v["answer"].as_str().unwrap().to_string(),
            first["value"].as_str().unwrap_or("").to_string(),
            first["source"].as_str().unwrap_or("").to_string(),
            v["importsNotLoaded"].as_u64().unwrap(),
        )
    };
    let want = |a: &str, v: &str, s: &str, n: u64| (a.to_string(), v.to_string(), s.to_string(), n);
    let main = "--css css/main.css";
    assert_eq!(
        ask(&format!("{main} --property left")),
        want("wins", "1px", "css/parts/a.css:1", 1)
    );
    // `:open` is not known everywhere.
    assert_eq!(ask(&format!("{main} --property color")).0, "depends");
    let text = d.ok("explain --html p.html --select .b --css css/main.css --property color");
    assert!(text.contains("--supports \"selector(:open)\""), "{text}");
    let supports = format!("{main} --property color --supports selector(:open)");
    assert_eq!(ask(&supports), want("wins", "tan", "css/c.css:1", 1));
    // Without a language in the page, the server can have one.
    assert_eq!(
        ask(&format!("{main} --property order")),
        want("wins", "2", "css/c.css:1", 1)
    );
    let page =
        "explain --css css/c.css --class b --exact --parent html --property order --format json";
    assert!(d.ok(page).contains("\"answer\": \"depends\""));
    assert!(
        d.ok(&format!("{page} --lang de-CH"))
            .contains("\"answer\": \"wins\"")
    );
    assert!(
        d.ok(&format!("{page} --lang en"))
            .contains("\"answer\": \"unset\"")
    );
    // A directory: what is imported there is not loaded twice.
    assert_eq!(ask("--css css --property left").2, "css/parts/a.css:1");
    let style = "--css css/style.css --property order";
    assert_eq!(ask(style).0, "unset");
    assert_eq!(
        ask(&format!("{style} --container style(--tone:loud)")).0,
        "wins"
    );
}

#[test]
fn explaining_one_situation() {
    let d = Dir::new("explain-situation");
    d.write(
        "a.css",
        "@layer a, b; @media print { @layer c { } } \
         .btn { color: red } .btn:hover { color: tan } .card:hover .btn { top: 1px } \
         @media (width < 40rem) { .btn { left: 1px } } \
         @media (prefers-color-scheme: dark) { @layer d { .btn { right: 1px } } } \
         @layer e { .btn { right: 2px } } \
         @scope (.card) { .btn { order: 1 } } @scope (.page) { .btn { order: 2 } }",
    );
    let ask = |args: &[&str]| {
        let mut all = vec!["explain", "--css", "a.css", "--class", "btn", "--exact"];
        all.extend([
            "--format", "json", "--parent", "div.card", "--parent", "div.page",
        ]);
        all.extend(["--parent", "html"]);
        all.extend(args);
        let o = Command::new(env!("CARGO_BIN_EXE_ubis"))
            .args(all)
            .current_dir(&d.0)
            .output()
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        let first = &v["candidates"][0];
        let answer = v["answer"].as_str().unwrap();
        match answer {
            "wins" => format!("wins {}", first["value"].as_str().unwrap()),
            _ if first["role"] == "cannot apply" => {
                format!("{answer}: {}", first["because"].as_str().unwrap())
            }
            _ => answer.to_string(),
        }
    };
    assert_eq!(ask(&["--property", "color"]), "depends");
    assert_eq!(ask(&["--property", "color", "--state", "none"]), "wins red");
    assert_eq!(
        ask(&["--property", "color", "--state", "hover"]),
        "wins tan"
    );
    assert_eq!(
        ask(&["--property", "color", "--state", "not-hover"]),
        "wins red"
    );
    // Who is over the button is over the card.
    assert_eq!(ask(&["--property", "top", "--state", "hover"]), "wins 1px");
    let at = |width: &str| ask(&["--property", "left", "--media", width]);
    assert_eq!(at("width: 639px"), "wins 1px");
    assert_eq!(
        at("width: 640px"),
        "unset: the condition around it does not hold"
    );
    // Where the condition does not hold, the layer in it has no name either.
    let scheme = |s: &str| ask(&["--property", "right", "--media", s, "--media", "screen"]);
    assert_eq!(scheme("prefers-color-scheme: dark"), "wins 2px");
    assert_eq!(scheme("prefers-color-scheme: light"), "wins 2px");
    assert_eq!(ask(&["--property", "right"]), "undecided");
    assert_eq!(ask(&["--property", "order"]), "wins 1");

    for bad in [
        "--state hovr",
        "--state before",
        "--media tty",
        "--media width",
    ] {
        let args = format!("explain --css a.css --class btn --property top {bad}");
        assert_eq!(d.code(&args), 2, "{bad}");
    }

    d.ok("init");
    let recipe = "explain --recipe button --property background-color --format json";
    let answer = |more: &str| {
        let v: serde_json::Value =
            serde_json::from_str(&d.ok(&format!("{recipe} {more}"))).unwrap();
        v["answer"].as_str().unwrap().to_string()
    };
    assert_eq!(answer(""), "depends");
    assert_eq!(answer("--state none"), "wins");
}

#[test]
fn optimize_says_why_it_leaves_a_file() {
    let d = Dir::new("optimize-open");
    d.write("a.css", ".a { top: 0; top: 0 }\n.b { left: 0");
    let text = d.ok("optimize --input a.css --dry-run");
    assert!(text.contains("a.css:2: this is never closed"), "{text}");
    assert!(text.contains("0 rewrite(s), 0 rule(s)"), "{text}");
}

#[test]
fn an_undefined_variable_is_one_finding() {
    let d = Dir::new("undefined-once");
    let uses = "color: var(--x); ".repeat(5);
    d.write("a.ubis.css", &format!("@recipe a {{ {uses} }}"));
    let text = d.ok("check --input a.ubis.css");
    assert_eq!(text.matches("UB1201").count(), 1, "{text}");
    assert_eq!(text.matches("used here too").count(), 2, "{text}");
    assert!(text.contains("and in 2 more places"), "{text}");
}
