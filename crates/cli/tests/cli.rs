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
fn analyze_follows_imports() {
    let d = Dir::new("analyze-imports");
    d.write("a.css", "@import 'sub/b.css' print; @import 'https://x.y/z.css'; .a{color:var(--x)}\n@import 'c.css';");
    d.write(
        "sub/b.css",
        "@import '../a.css'; :root{--x:red}\n.b{colr:red}",
    );
    d.write("c.css", ".c{colr:red}");
    let read = |args: &str| -> serde_json::Value { serde_json::from_str(&d.ok(args)).unwrap() };
    let v = read("analyze a.css --format json");
    assert_eq!(
        v["files"],
        serde_json::json!(["a.css", "sub/b.css", "c.css"])
    );
    let found: Vec<_> = v["diagnostics"].as_array().unwrap().iter().collect();
    // `--x` is known. `c.css` comes too late to be loaded, but is checked.
    let codes: Vec<_> = found.iter().map(|x| x["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["UB3005", "UB0004", "UB0004"]);
    assert_eq!(found[1]["locations"][0]["file"], "sub/b.css");
    assert_eq!(found[1]["locations"][0]["line"], 2);
    // An address on the web is never loaded, and the report says so.
    let open = v["notModeled"].as_array().unwrap().iter();
    let web = open.filter(|u| u["reason"] == "@import target is not loaded");
    assert_eq!(web.count(), 1);
}

#[test]
fn a_file_imported_twice_is_reported_once() {
    let d = Dir::new("analyze-twice");
    d.write("a.css", "@import 'b.css' print; @import 'b.css' screen;");
    d.write("b.css", ".b{top:0} .c{top:1px} .b{top:0}");
    let v: serde_json::Value = serde_json::from_str(&d.ok("analyze a.css --format json")).unwrap();
    assert_eq!(v["diagnostics"].as_array().unwrap().len(), 1);
}

#[test]
fn external_css_includes_what_it_imports() {
    let d = Dir::new("external-imports");
    d.write(
        "a.ubis.css",
        "@recipe b { @axis t(danger); @variant t(danger) { top: 0 } }",
    );
    d.write("lib/index.css", "@import 'parts/ranger.css';");
    d.write("lib/parts/ranger.css", ".ranger { top: 0 }");
    d.write("p.html", "<i class='b ranger'></i>");
    let args = "check --strict --input a.ubis.css --markup p.html --external-css";
    d.ok(&format!("{args} lib/index.css"));
    d.write("lib/index.css", "");
    assert_eq!(d.code(&format!("{args} lib/index.css")), 1);
}

#[test]
fn explain_finds_slots_in_deeply_nested_recipes() {
    let d = Dir::new("explain-deep");
    d.write(
        "a.ubis.css",
        "@recipe card { @axis t(p, q) default(p); @slot title { color: gray } \
           @variant t(p) { @slot title { color: blue } } \
           @variant t(q) { @slot title { color: red } } }",
    );
    d.ok("compile --input a.ubis.css --out-dir out");
    for (depth, want) in [
        (3, "blue"),
        (4, "red"),
        (5, "blue"),
        (6, "red"),
        (9, "blue"),
    ] {
        let open: String = (0..depth)
            .map(|i| format!("<div class='card {}'>", if i % 2 == 0 { "p" } else { "q" }))
            .collect();
        d.write(
            "p.html",
            &format!(
                "<!doctype html><html><head><title>x</title></head><body>{open}\
                 <b class='card__title'></b>{}</body></html>",
                "</div>".repeat(depth)
            ),
        );
        let answer = d.ok(
            "explain --css out/ubis.css --html p.html --select b --property color --format json",
        );
        let v: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(v["answer"], "wins", "{depth}: {v:#}");
        assert_eq!(v["candidates"][0]["value"], want, "{depth}");
    }
}

#[test]
fn explain_does_not_let_invalid_values_win() {
    let d = Dir::new("explain-invalid");
    d.write(
        "a.css",
        ".a{color:red;display:block} .a{color:rgb(hello);display:banana} .b{colr:red}",
    );
    let ask = |class: &str, property: &str| -> Vec<(String, String)> {
        let args =
            format!("explain --css a.css --class {class} --format json --property {property}");
        let v: serde_json::Value = serde_json::from_str(&d.ok(&args)).unwrap();
        let rows = v["candidates"].as_array().unwrap().iter();
        let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
        rows.map(|r| (text(&r["value"]), text(&r["role"])))
            .collect()
    };
    let row = |a: &str, b: &str| (a.to_string(), b.to_string());
    let want = [row("red", "wins"), row("rgb(hello)", "cannot apply")];
    assert_eq!(ask("a", "color"), want);
    let want = [row("banana", "wins when it applies"), row("block", "wins")];
    assert_eq!(ask("a", "display"), want);
    // A newer browser could know it, whatever it does there.
    let want = [row("red", "wins when it applies")];
    assert_eq!(ask("b", "color"), want);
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
    assert!(text.contains("1 stylesheet(s) not loaded"), "{text}");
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

#[test]
fn findings_can_be_ignored() {
    let d = Dir::new("ignore");
    let config = |more: &str| {
        let list = r#""input":["s"],"markup":["m"],"externalCss":["x.css"]"#;
        d.write("ubis.config.json", &format!("{{{list}{more}}}"));
    };
    config("");
    d.write(
        "s/a.ubis.css",
        "@recipe btn {\n  @axis tone(danger, quiet) default(quiet);\n  @variant tone(danger) { color: red; }\n  \
         /* ubis-ignore UB0004: only in a preview browser */\n  colr: red;\n}\n",
    );
    d.write("x.css", ".x { colr: red }\n.y { colr: red }\n");
    d.write(
        "m/a.html",
        "<!-- ubis-ignore UB4001: shows the mistake -->\n<b\n  class=\"btn danger quiet\"></b>\n",
    );
    assert!(d.ok("check --strict").ends_with("0 note(s), 2 ignored\n"));
    d.ok("compile --strict");

    // What is not ignored here is still found there.
    assert_eq!(d.code("analyze x.css --strict"), 1);
    d.write(
        "x.css",
        ".x { colr: red } /* ubis-ignore UB0004 */\n.y { colr: red }\n",
    );
    let text = d.ok("analyze x.css");
    assert!(
        text.contains("x.css:2:6") && !text.contains("x.css:1"),
        "{text}"
    );

    // For the whole project, which also reaches `analyze`.
    config(r#","severity":{"UB0004":"off","UB4001":"warning","UB0010":"error"}"#);
    let text = d.run("analyze x.css");
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("error[UB0010]") && !text.contains("colr`"),
        "{text}"
    );
    d.write("m/a.html", "<b class=\"btn danger quiet\"></b>\n");
    let text = d.ok("check");
    assert!(text.contains("warning[UB4001]"), "{text}");

    // Never what stops the compiler.
    config(r#","severity":{"UB1101":"off"}"#);
    assert_eq!(d.code("check"), 2);
    config("");
    d.write(
        "s/b.ubis.css",
        "/* ubis-ignore UB1107: no */\n@recipe b { @compose c; }\n",
    );
    assert_eq!(d.code("compile"), 1);
}

#[test]
fn sarif_and_markdown() {
    let d = Dir::new("sarif");
    d.write(
        "a b.css",
        ".é { colr: red }\n.b { colr: red; padding: 4 }\n",
    );
    let v: serde_json::Value = serde_json::from_str(&run_with_space(
        &d,
        &["analyze", "a b.css", "--format", "sarif"],
    ))
    .unwrap();
    let run = &v["runs"][0];
    let first = &run["results"][0];
    let place = &first["locations"][0]["physicalLocation"];
    assert_eq!(place["artifactLocation"]["uri"], "a%20b.css");
    assert_eq!(
        place["region"],
        serde_json::json!({ "startLine": 1, "startColumn": 6, "endLine": 1, "endColumn": 10 })
    );
    assert_eq!(first["relatedLocations"].as_array().unwrap().len(), 1);
    let rule = &run["tool"]["driver"]["rules"][first["ruleIndex"].as_u64().unwrap() as usize];
    assert_eq!(rule["id"], first["ruleId"]);

    d.write(
        "a.css",
        ".a { color: red }\n@media print { .a.b { color: blue } }\n",
    );
    let text = d.ok("explain --css a.css --class a --property color --format markdown");
    assert!(
        text.starts_with(
            "## Why `color` has its value\n\n1. **wins when it applies**: `color: blue`"
        ) && text.contains("   - under `@media print`")
            && text.contains("2. **wins**: `color: red`, from `.a` (0,1,0) in `a.css:1`"),
        "{text}"
    );
}

/// For arguments with spaces.
fn run_with_space(d: &Dir, args: &[&str]) -> String {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ubis"));
    let out = c.args(args).current_dir(&d.0).output().unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn findings_in_some_directories_are_left_out() {
    let d = Dir::new("check-exclude");
    d.write("ubis.config.json", r#"{"exclude":["legacy","a/old.html"]}"#);
    let bad = ".v{colr:red}.p-4{padding:1rem}.p-8{padding:2rem}:root{--v:1px}";
    d.write("legacy/a.css", bad);
    d.write("src/a.css", "@import '../legacy/a.css';.x{widht:var(--v)}");
    d.write("src/b.css", ".y{width:var(--v)}");
    // The same finding in several places.
    d.write("a/old.html", "<p class='p-4 p-8'>");
    d.write("b/new.html", "<p class='p-4 p-8'>");
    d.write("legacy/old.html", "<p class='p-4 p-8'>");
    let check = |args: &str| -> (Vec<String>, u64) {
        let out = d.ok(&format!("check {args} --format json"));
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let mut found: Vec<String> = Vec::new();
        for x in v["diagnostics"].as_array().unwrap() {
            let file = x["locations"][0]["file"].as_str().unwrap();
            found.push(format!("{} {file}", x["code"].as_str().unwrap()));
        }
        found.sort();
        (found, v["ignored"].as_u64().unwrap())
    };
    // Its classes and variables are known all the same.
    let (found, ignored) = check(".");
    assert_eq!(found, ["UB0004 src/a.css", "UB5001 b/new.html"]);
    assert!(ignored >= 3, "{ignored}");
    // Whoever names it wants to know.
    let named = check("legacy").0;
    assert_eq!(named, ["UB0004 legacy/a.css", "UB5001 legacy/old.html"]);
    let fix = d.ok("fix --dry-run --suggested --allow-dirty");
    assert!(
        fix.contains("src/a.css") && !fix.contains("+++ b/legacy"),
        "{fix}"
    );
}

#[test]
fn any_project_can_be_checked() {
    let d = Dir::new("check-site");
    assert_eq!(d.code("check"), 2);
    d.write(
        "css/site.css",
        "@import 'base.css';\n.p-4{padding:1rem}\n.p-8{padding:2rem}\n@media (width>=40rem){.md\\:p-1{padding:1px}}\n.a{color:var(--by-script)}",
    );
    d.write("css/base.css", ".x{colr:red}\n.x{color:var(--no)}");
    d.write("css/site.min.css", ".x{colr:red}");
    d.write("css/other.scss", "$a: 1;");
    d.write("dist/out.css", ".x{colr:red}");
    d.write(
        "index.html",
        "<p class='p-8 p-4'>a</p>\n<p class='p-4 md:p-1' style=\"top:0;widht:1px\">é</p>\n<p class='{% if a %} p-4 {% else %} p-8 {% endif %}'>",
    );
    d.write(
        "App.vue",
        "<template><i class='p-4 deep'/></template>\n<style scoped>\n:deep(.b) { padding: 1px }\n.deep { widht: 1px }\n</style>",
    );
    d.write(
        "App.tsx",
        "<a style={{'--by-script':1}} className={clsx('p-8', on && 'p-4')} />;\n<b className={cn('p-4 p-8')} />;\n<Card className='p-4 p-8' />",
    );
    let v: serde_json::Value = serde_json::from_str(&d.ok("check --format json")).unwrap();
    let mut found: Vec<String> = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            let at = &x["locations"][0];
            format!(
                "{} {}:{}:{}",
                x["code"], at["file"], at["line"], at["column"]
            )
            .replace('"', "")
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            "UB0004 App.vue:4:9",
            "UB0004 css/base.css:1:4",
            "UB0004 index.html:2:36",
            "UB3004 css/base.css:2:14",
            "UB5001 App.tsx:1:60",
            "UB5001 index.html:1:15",
        ]
    );
    assert_eq!(
        v["skipped"].as_object().unwrap().len(),
        3,
        "{}",
        v["skipped"]
    );
    // Notes are counted, and shown when asked for.
    let text = d.ok("check .");
    assert!(text.contains("1 note(s) (--notes shows them)") && !text.contains("UB3004"));
    assert!(d.ok("check . --notes").contains("UB3004"));
    assert_eq!(d.code("check . --strict"), 1);
    // What is named is read, whatever it is called.
    assert_eq!(d.code("check --strict dist/out.css"), 1);
    assert_eq!(d.code("check --strict css/site.min.css"), 1);
    assert_eq!(d.code("check missing"), 2);
    // Comments and the configuration count here too.
    d.write("ubis.config.json", r#"{"severity":{"UB3004":"off"}}"#);
    d.write(
        "index.html",
        "<!-- ubis-ignore UB5001: on purpose -->\n<p class='p-8 p-4'>a</p>",
    );
    let text = d.ok("check index.html css/site.css --notes");
    assert!(text.contains("1 ignored") && !text.contains("UB5001") && !text.contains("UB3004"));
}

#[test]
fn a_project_with_recipes_is_checked_as_a_whole() {
    let d = Dir::new("check-site-recipes");
    d.write(
        "ui/b.ubis.css",
        "@recipe b { @axis t(danger, ok) default(ok); @variant t(danger) { colr: red } @variant t(ok) { top: 0 } }",
    );
    d.write("a.css", ".x{widht:1px}");
    d.write(
        "p.html",
        "<!-- ubis-ignore UB4001: a test -->\n<i class='b danger ok'></i><i class='b t:nope'></i>",
    );
    let v: serde_json::Value = serde_json::from_str(&d.ok("check . --format json")).unwrap();
    let list = v["diagnostics"].as_array().unwrap().iter();
    let mut codes: Vec<_> = list
        .map(|x| format!("{} {}", x["code"], x["locations"][0]["file"]))
        .collect();
    codes.sort();
    assert_eq!(
        codes.join(" ").replace('"', ""),
        "UB0004 a.css UB0004 ui/b.ubis.css UB4002 p.html"
    );
    assert_eq!(v["ignored"], 1);
}

/// Runs git in a directory of its own, whatever the settings of the machine.
fn git(d: &Dir, args: &[&str]) {
    let o = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(&d.0)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "git {args:?}\n{text}");
}

#[test]
fn corrections_that_change_nothing_are_made() {
    let d = Dir::new("fix");
    git(&d, &["init", "-q"]);
    let css = "\u{feff}.a {\r\n  color: red;\r\n  colr: tan;\r\n}\r\n\
               .a { color: red }\r\n.n { & b { top: 0; top: 0 } }";
    d.write("a.css", css);
    let page = "<style>.x{top:0;top:0}</style>\n<p class='x' style='widht: 1px'>";
    d.write("p.html", page);
    d.write(
        "made.css",
        ".m{top:0;top:0}\n/*# sourceMappingURL=made.css.map */",
    );
    let e = String::from_utf8(d.run("fix").stderr).unwrap();
    assert!(e.contains("a.css, which is not known to git"), "{e}");
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "x"]);

    // Looking changes nothing.
    let text = d.ok("fix --dry-run");
    assert!(text.contains("-  color: red;") && text.contains("would correct 2 finding(s)"));
    assert!(text.contains("made.css was made by a tool"), "{text}");
    assert!(text.contains("it is not proven"), "{text}");
    assert_eq!(d.read("a.css"), css);

    let v: serde_json::Value = serde_json::from_str(&d.ok("fix --format json")).unwrap();
    assert_eq!(v["written"], true);
    assert_eq!(v["corrected"].as_array().unwrap().len(), 2);
    assert_eq!(v["left"].as_array().unwrap().len(), 4, "{}", v["left"]);
    // The mark at the start and the ends of lines stay.
    assert_eq!(d.read("a.css"), css.replacen("  color: red;\r\n", "", 1));
    assert_eq!(d.read("p.html"), page.replacen("top:0;", "", 1));

    // What is not committed is not touched, unless that is said.
    let e = String::from_utf8(d.run("fix --suggested").stderr).unwrap();
    assert!(e.contains("a.css, which has changes that are not committed"));
    d.ok("fix --suggested --code ub0004 --allow-dirty p.html");
    assert!(d.read("p.html").contains("'width: 1px'"));
    assert!(d.read("a.css").contains("colr"));
    d.ok("fix --suggested --allow-dirty");
    assert!(d.read("a.css").contains("  color: tan;"));
    // Unless it is named.
    d.ok("fix made.css");
    assert!(d.read("made.css").starts_with(".m{top:0}"));
    assert_eq!(d.code("fix --code UB9999"), 2);
    // Without a terminal nobody says yes.
    d.write("b.css", ".b { colr: red }");
    assert!(d.ok("fix --interactive b.css").contains("you left it"));
    let left = fs::read_dir(&d.0).unwrap().flatten();
    assert!(
        !left
            .map(|e| e.file_name())
            .any(|n| n.to_string_lossy().contains(".tmp"))
    );
}

#[test]
fn corrections_that_make_it_worse_are_refused() {
    let d = Dir::new("fix-worse");
    // Corrected, it would be a repetition.
    d.write(
        "a.css",
        ".a { colr: red }\n.a { color: red }\n.b { widht: 1px }",
    );
    let text = d.ok("fix --suggested --allow-dirty");
    assert!(text.contains("it would lead to UB3001"), "{text}");
    assert!(d.read("a.css").starts_with(".a { colr: red }"));
    assert!(d.read("a.css").ends_with(".b { width: 1px }"));
    // Two files that repeat each other may not be on the same page.
    d.write("a.css", ".a { top: 0 }");
    d.write("b.css", ".a { top: 0 }");
    assert!(d.ok("fix").contains("corrected 0 finding(s)"));
}

#[test]
fn explaining_a_page_with_its_own_styles() {
    let d = Dir::new("explain-own");
    d.write(
        "site/css/base.css",
        ":root { --text: #222 }\nbody { color: var(--text) }",
    );
    d.write(
        "site/css/app.css",
        "@import 'more.css';\n.btn { background: var(--accent, teal) }",
    );
    d.write("site/css/more.css", ".btn { order: 1 }");
    d.write("site/css/print.css", ".btn { order: 2 }");
    d.write(
        "site/page.html",
        "<!doctype html>\n<html><head><link rel=stylesheet href=css/base.css>\n\
         <link rel=stylesheet href=/css/app.css><link rel=stylesheet href='https://x.test/y.css'>\n\
         <link rel=stylesheet media=print href=css/print.css>\n\
         <style>\n.btn { top: 1px }</style><style media=print>.btn { top: 2px }</style></head>\n\
         <body><main style='--accent: navy'>\n<a class=btn>x<b>y</b></a></main></body></html>",
    );
    let ask = |select: &str, property: &str| {
        let args = format!(
            "explain --html site/page.html --select {select} --media screen --format json --property {property}"
        );
        let v: serde_json::Value = serde_json::from_str(&d.ok(&args)).unwrap();
        v
    };
    let v = ask(".btn", "background-color");
    assert_eq!(v["value"]["text"], "navy");
    assert_eq!(
        v["value"]["variables"][0]["from"]["source"],
        "site/page.html:7"
    );
    assert_eq!(v["importsNotLoaded"], 1);
    let v = ask("b", "color");
    assert_eq!(v["value"]["kind"], "inherited");
    assert_eq!(v["value"]["from"]["source"], "site/css/base.css:2");
    let v = ask(".btn", "top");
    assert_eq!(v["candidates"][0]["source"], "site/page.html:6");
    assert_eq!(v["candidates"][1]["role"], "cannot apply");
    let v = ask(".btn", "order");
    assert_eq!(v["candidates"][0]["source"], "site/css/more.css:1");
    assert_eq!(ask("b", "--text")["value"]["text"], "#222");
    // Named files replace those of the page.
    let text =
        d.ok("explain --html site/page.html --select .btn --css site/css/more.css --property top");
    assert!(
        text.contains("the browser's default for `a.btn` counts"),
        "{text}"
    );
    assert_eq!(d.code("explain --property color"), 2);
}

fn codes(d: &Dir, args: &str) -> (Vec<String>, u64) {
    let o = d.run(&format!("{args} --format json"));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|_| panic!("{args}\n{}", String::from_utf8_lossy(&o.stderr)));
    let mut list: Vec<String> = Vec::new();
    for x in v["diagnostics"].as_array().unwrap() {
        let file = x["locations"][0]["file"].as_str().unwrap();
        list.push(format!("{} {file}", x["code"].as_str().unwrap()));
    }
    list.sort();
    (list, v["known"].as_u64().unwrap())
}

#[test]
fn known_findings_in_a_file() {
    let d = Dir::new("baseline");
    d.write("a.css", ".a { colr: red }\n.b { widht: 1px }");
    assert_eq!(d.code("check --baseline known.json"), 2, "there is none");
    assert_eq!(d.code("check --update-baseline"), 2);
    assert_eq!(d.code("check --strict"), 1);
    d.ok("check --strict --baseline known.json --update-baseline");
    let file = d.read("known.json");
    let text = d.ok("check --strict --baseline known.json");
    assert!(text.contains("not shown: 2 known finding(s)"), "{text}");
    // Lines move, and what is new is found.
    d.write(
        "a.css",
        "\r\n.n { top: 0 }\r\n.a { colr: red }\r\n.b { widht: 1px }",
    );
    d.ok("check --strict --baseline known.json");
    d.write("b.css", ".a { colr: red }");
    assert_eq!(d.code("check --strict --baseline known.json"), 1);
    let found = codes(&d, "check --baseline known.json");
    assert_eq!(found, (vec!["UB0004 b.css".to_string()], 2));
    let sarif = d.run("check --baseline known.json --format sarif").stdout;
    let sarif = String::from_utf8(sarif).unwrap();
    assert!(
        sarif.contains("b.css") && !sarif.contains("a.css"),
        "{sarif}"
    );
    // Checking does not change it.
    assert_eq!(d.read("known.json"), file);
    d.write("known.json", "{}");
    assert_eq!(d.code("check --baseline known.json"), 2);
}

#[test]
fn known_findings_of_another_commit() {
    let d = Dir::new("since");
    git(&d, &["init", "-q", "-b", "trunk"]);
    d.write(
        "a.css",
        "@import 'gone.css';\n.a { colr: red }\n.used { top: 0 }",
    );
    d.write("gone.css", ".g { widht: 1px }");
    d.write("ui/b.ubis.css", "@recipe b { colr: tan }");
    d.write("ui/c.css", "@import '../gone.css';");
    d.write("p.html", "<p class='used'>");
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "one"]);
    let none = |n| (Vec::<String>::new(), n);
    assert_eq!(codes(&d, "check --since HEAD"), none(3));

    // On a branch, with changes that are not committed.
    git(&d, &["checkout", "-qb", "work"]);
    d.write(
        "a.css",
        "\n\n@import 'gone.css';\n.used { top: 0 }\n.a { colr: red }",
    );
    git(&d, &["commit", "-qam", "two"]);
    assert_eq!(codes(&d, "check --since trunk"), none(3));
    d.write("new.css", ".n { colr: red }");
    assert_eq!(codes(&d, "check --since trunk").0, ["UB0004 new.css"]);
    assert_eq!(d.code("check --strict --since trunk"), 1);
    // Only below a directory, and for one file.
    assert_eq!(codes(&d, "check ui --since trunk"), none(2));
    assert_eq!(codes(&d, "check a.css --since trunk").0, [""; 0]);
    fs::remove_file(d.0.join("new.css")).unwrap();
    // What it imports from elsewhere has a past too.
    d.write("gone.css", ".g { widht: 1px }\n.h { colr: red }");
    assert_eq!(
        codes(&d, "check a.css --since trunk").0,
        ["UB0004 gone.css"]
    );
    let there = Command::new(env!("CARGO_BIN_EXE_ubis"))
        .args(["check", "c.css", "../a.css", "--strict", "--since", "trunk"])
        .current_dir(d.0.join("ui"))
        .output()
        .unwrap();
    let there = String::from_utf8(there.stdout).unwrap();
    assert!(
        there.contains("`colr`") && !there.contains("`widht`"),
        "{there}"
    );
    git(&d, &["checkout", "-q", "gone.css"]);
    // What git ignores has none, and is taken as it is.
    d.write(".git/info/exclude", "dist");
    d.write("dist/x.css", ".x { colr: red }");
    assert_eq!(codes(&d, "check . dist/x.css --since trunk"), none(4));

    // What was corrected there in the meantime is not a finding of this branch.
    git(&d, &["checkout", "-q", "trunk"]);
    d.write("a.css", "@import 'gone.css';\n.used { top: 0 }");
    git(&d, &["commit", "-qam", "three"]);
    git(&d, &["checkout", "-q", "work"]);
    assert_eq!(codes(&d, "check --since trunk"), none(3));

    // Files that are gone, of every kind.
    fs::remove_file(d.0.join("gone.css")).unwrap();
    fs::remove_file(d.0.join("ui/b.ubis.css")).unwrap();
    let (found, known) = codes(&d, "check --since trunk");
    assert!(!found.iter().any(|f| f.starts_with("UB0004")), "{found:?}");
    assert_eq!(known, 1);

    let before = d.read("a.css");
    assert_eq!(d.code("check --since nothing"), 2);
    assert_eq!(d.code("check --since=--all"), 2);
    assert_eq!(d.code("check --since trunk --baseline x.json"), 2);
    assert_eq!(d.read("a.css"), before);
}

#[test]
fn a_change_in_one_file_is_a_finding_in_another() {
    let d = Dir::new("since-elsewhere");
    git(&d, &["init", "-q"]);
    d.write("a.css", ".one { top: 0 }\n.two { left: 0 }");
    d.write("p.html", "<p class='one two'>");
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "one"]);
    assert_eq!(codes(&d, "check --since HEAD"), (vec![], 0));
    d.write("a.css", ".one { left: 1px }\n.two { left: 0 }");
    // The page is as it was.
    let (found, _) = codes(&d, "check --since HEAD");
    assert_eq!(found, ["UB5001 p.html"]);
}

/// Another name for a directory.
fn link(from: &Path, to: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, from).unwrap();
    // A symbolic link needs special rights there, and a junction does not.
    #[cfg(windows)]
    {
        let made = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([from, to])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

#[test]
fn sources_with_absolute_names() {
    let d = Dir::new("source-names");
    d.write("real/src/a.scss", ".a { widht: 1px }\n");
    link(&d.0.join("link"), &d.0.join("real"));
    let real = Dir(d.0.join("real"));
    let slashes = |p: &Path| p.display().to_string().replace('\\', "/");
    let (here, other) = (slashes(&real.0), slashes(&d.0.join("link")));
    // Without `C:`, as `/` is the root of the same drive.
    let bare = |p: &str| p[p.find('/').unwrap() + 1..].to_string();
    for name in [
        format!("file:///{}/src/a.scss", here.trim_start_matches('/')),
        // The compiler ran in the same directory by another name.
        format!("file:///{}/src/a.scss", other.trim_start_matches('/')),
        format!("{other}/src/a.scss"),
        // Lightning CSS leaves out the first `/`.
        format!("{}/src/a.scss", bare(&here)),
        format!("{}/src/a.scss", bare(&other)),
    ] {
        let map =
            format!(r#"{{"version":3,"sources":["{name}"],"names":[],"mappings":"AAAA,KAAK"}}"#);
        real.write("dist/a.css.map", &map);
        real.write(
            "dist/a.css",
            ".a{widht:1px}\n/*# sourceMappingURL=a.css.map */",
        );
        let text = real.ok("check dist/a.css");
        assert!(text.contains("from src/a.scss:1"), "{name}\n{text}");
    }
}

#[test]
fn findings_in_generated_css_name_the_source() {
    let d = Dir::new("source-maps");
    let scss = "$c: red;\n@mixin m { colr: $c; }\n.a {\n  .b & { widht: 1px; @include m; }\n}\n";
    d.write("src/a.scss", scss);
    let css = ".b .a {\n  widht: 1px;\n  colr: red;\n}\n/*# sourceMappingURL=a.css.map */\n";
    d.write("dist/a.css", css);
    // As Sass 2.3 writes it, with paths from the map.
    let map = r#"{"version":3,"sourceRoot":"","sources":["../src/a.scss"],"names":[],
        "mappings":"AAGE;EAAO;EAFE,MADP"}"#;
    d.write("dist/a.css.map", map);
    let text = d.ok("check dist/a.css");
    let from =
        "--> dist/a.css:3:3  colr: red;\n      from src/a.scss:2:12  @mixin m { colr: $c; }\n";
    assert!(text.contains(from), "{text}");
    let v: serde_json::Value =
        serde_json::from_str(&d.ok("analyze dist/a.css --format json")).unwrap();
    let at = &v["diagnostics"][0]["locations"][0];
    assert_eq!(at["file"], "dist/a.css");
    assert_eq!(at["origin"]["file"], "src/a.scss");
    assert_eq!(at["origin"]["line"], 4);

    // Services show what is in the repository.
    let v: serde_json::Value =
        serde_json::from_str(&d.ok("check dist/a.css --format sarif")).unwrap();
    let r = &v["runs"][0]["results"][0];
    let place = |v: &serde_json::Value| v["physicalLocation"].clone();
    let first = place(&r["locations"][0]);
    assert_eq!(first["artifactLocation"]["uri"], "src/a.scss");
    assert_eq!(first["region"]["startLine"], 4);
    let second = place(&r["relatedLocations"][0]);
    assert_eq!(second["artifactLocation"]["uri"], "dist/a.css");

    let text = d.ok("explain --css dist/a.css --class a --property widht");
    assert!(
        text.contains("dist/a.css:2, from src/a.scss:4:10"),
        "{text}"
    );
    let text = d.ok("fix --suggested --dry-run --allow-dirty dist");
    assert!(text.contains("correct src/a.scss:4:10 instead"), "{text}");

    // In a minified file, what is shown is the place and not the line.
    d.write(
        "dist/min.css",
        &format!("{}.z{{widht:2px}}", ".y{top:0}".repeat(50)),
    );
    let text = d.ok("check dist/min.css");
    assert!(text.contains("min.css:1:454  widht:2px}"), "{text}");

    // Lines of other files are not shown, and maps are not fetched.
    d.write("secret.txt", "first\nsecond");
    d.write("dist/a.css.map", &map.replace("src/a.scss", "secret.txt"));
    let text = d.ok("check dist/a.css");
    assert!(text.contains("from secret.txt:2") && !text.contains("second"));
    for broken in ["{", "{}", "[1]"] {
        d.write("dist/a.css.map", broken);
        assert!(!d.ok("check dist/a.css").contains("from"));
    }
    d.write(
        "dist/a.css",
        &css.replace("a.css.map", "https://a.example/m"),
    );
    assert!(!d.ok("check dist/a.css").contains("from"));
}

#[test]
fn every_place_of_a_class_without_effect() {
    let d = Dir::new("places");
    d.write("a.css", ".p-4 { top: 1px }\n.p-8 { top: 2px }");
    let line = "<p class='p-4 p-8'></p>\n";
    d.write("p.html", &line.repeat(6));
    let text = d.ok("check");
    // What wins is said once, and is not one of the places.
    assert_eq!(text.matches("here too").count(), 2, "{text}");
    assert!(text.contains("(this wins)") && text.contains("and in 3 more places"));
    let read = |args: &str| -> serde_json::Value { serde_json::from_str(&d.ok(args)).unwrap() };
    let v = read("check --format json");
    let list = v["diagnostics"][0]["locations"].as_array().unwrap();
    let lines = |file: &str| -> Vec<u64> {
        let all = list.iter().filter(|l| l["file"] == file);
        all.map(|l| l["line"].as_u64().unwrap()).collect()
    };
    assert_eq!(lines("p.html"), [1, 2, 3, 4, 5, 6]);
    assert_eq!(lines("a.css"), [2, 1]);

    d.ok("check --baseline b.json --update-baseline");
    let known: serde_json::Value = serde_json::from_str(&d.read("b.json")).unwrap();
    assert_eq!(known["findings"][0]["count"], 6);
    // One of them is ignored, and the others stay, with what wins.
    let ignored = format!("<!-- ubis-ignore UB5001: a test -->\n{}", line.repeat(2));
    d.write("p.html", &ignored);
    let text = d.ok("check");
    assert!(
        text.contains("p.html:3:") && text.contains("(this wins)"),
        "{text}"
    );
    assert!(
        !text.contains("here too") && text.contains("1 ignored"),
        "{text}"
    );
}

#[test]
fn renaming_a_name_everywhere() {
    let d = Dir::new("rename");
    git(&d, &["init", "-q"]);
    d.write("a.css", ".btn { --gap: 1px; gap: var(--gap) }\r\n");
    d.write("m.module.css", ".btn { composes: btn from global }");
    d.write("made.css", ".btn{}\n/*# sourceMappingURL=made.css.map */");
    d.write("style.scss", ".btn { top: 0 }");
    d.write(
        "x.jsx",
        "import s from './m.module.css';\nf('btn');\n<b className=\"btn\" id={s.btn} />;",
    );
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "x"]);

    // Options may follow a name that looks like one.
    let text = d.ok("rename --gap --space --dry-run");
    assert!(
        text.contains("would change 2 place(s) of `--gap` in 1 file(s)"),
        "{text}"
    );
    assert!(d.read("a.css").contains("--gap"));

    let v: serde_json::Value =
        serde_json::from_str(&d.ok("rename .btn .button --format json")).unwrap();
    assert_eq!(v["written"], true);
    assert_eq!(v["changed"].as_array().unwrap().len(), 3);
    let left = v["left"].as_array().unwrap();
    let left: Vec<_> = left
        .iter()
        .map(|l| l["location"]["file"].as_str().unwrap())
        .collect();
    assert_eq!(left, ["made.css", "x.jsx"]);
    assert_eq!(v["notes"][0], "1 `.scss` file(s) were not read");
    assert_eq!(
        d.read("a.css"),
        ".button { --gap: 1px; gap: var(--gap) }\r\n"
    );
    assert_eq!(
        d.read("m.module.css"),
        ".btn { composes: button from global }"
    );
    let script = d.read("x.jsx");
    assert!(
        script.contains("f('btn');\n<b className=\"button\" id={s.btn} />"),
        "{script}"
    );

    // Not over what git has no copy of.
    let e = String::from_utf8(d.run("rename .btn .knob --of m.module.css").stderr).unwrap();
    assert!(e.contains("m.module.css, which has changes"), "{e}");
    d.ok("rename .btn .knob --of m.module.css --allow-dirty");
    assert!(d.read("m.module.css").starts_with(".knob {"));
    assert!(d.read("x.jsx").contains("id={s.knob}"));
    for wrong in [
        ".nothing .x",
        ".button x{y",
        "button x",
        ".button .btn --of a.css",
    ] {
        assert_eq!(d.code(&format!("rename {wrong} --dry-run")), 2, "{wrong}");
    }
}

#[test]
fn a_recipe_is_not_renamed_by_halves() {
    let d = Dir::new("rename recipe");
    d.write(
        "a.ubis.css",
        "@recipe btn { @slot icon { top: 0 } }\n.other { top: 0 }",
    );
    d.write("x.html", "<p class='btn other'>");
    let run = |args: &str| String::from_utf8(d.run(args).stderr).unwrap();
    let e = run("rename .btn .x --dry-run");
    assert!(e.contains("the recipe at a.ubis.css:1:9"), "{e}");
    let text = d.ok("rename .other .x --dry-run");
    assert!(text.contains("would change 2 place(s)"), "{text}");
}

#[test]
fn only_stylesheets_are_read_through_imports() {
    let d = Dir::new("import-other");
    d.write(".env", "SECRET=abc {colr: red}");
    d.write("a.css", "@import '.env'; @import 'b.CSS?x'; .a { top: 0 }");
    d.write("b.CSS", ".b { colr: red }");
    for args in ["check .", "check a.css", "analyze a.css"] {
        let o = d.run(args);
        let text = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
        assert!(!text.contains("SECRET"), "{text}");
        assert!(text.contains("b.CSS"), "{args}: {text}");
    }
}

#[test]
fn a_changed_stylesheet_is_compared() {
    let d = Dir::new("verify");
    d.write("a.css", ".a, .b { top: 0; left: 0 }\n.c { top: 1px }");
    d.write(
        "b.css",
        ".b { left: 0; top: 0 }\n.a { top: 0; left: 0 }\n.c { top: 1px }",
    );
    assert_eq!(
        d.ok("verify a.css b.css"),
        "same: b.css\nthese stylesheets give every element the same styles as before\n"
    );
    d.write("b.css", ".c { top: 1px }\n.a, .b { top: 0; left: 1px }");
    let o = d.run("verify a.css b.css --format json");
    assert_eq!(o.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["same"], false);
    let l = v["files"][0]["differences"].as_array().unwrap();
    let kinds: Vec<_> = l.iter().map(|d| d["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["gone", "new", "order"], "{l:?}");
    assert_eq!(l[0]["old"]["line"], 1);
    assert_eq!(l[2]["second"]["text"], ".a, .b { top: 0 }");
    d.write("c.css", ".a { top: 0");
    assert!(!d.run("verify a.css c.css").status.success());
    for wrong in [
        "verify a.css",
        "verify a.css d.css",
        "verify a.css b.css c.css",
        "verify a.css x.scss",
    ] {
        assert_eq!(d.code(wrong), 2, "{wrong}");
    }
}

#[test]
fn everything_since_a_commit_is_compared() {
    let d = Dir::new("verify-since");
    git(&d, &["init", "-q"]);
    d.write("a.css", "@import 'sub/b.css';\n.a { top: 0 }\n");
    d.write("sub/b.css", ".b { top: 0; left: 0 }");
    d.write(
        "x.vue",
        "<template><p class=\"a\"/></template>\n<style>.v { top: 0; left: 0 }</style>",
    );
    d.write("r.ubis.css", "@recipe r { top: 0 }");
    d.write("y.html", "<p>");
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "x"]);
    assert_eq!(d.ok("verify --since HEAD"), "no stylesheet changed\n");

    d.write("sub/b.css", ".b { left: 0 }\r\n\r\n.b { top: 0 }");
    d.write(
        "x.vue",
        "<template><p class=\"a\"/></template>\n<style>.v { left: 0; top: 0 }</style>",
    );
    d.write("y.html", "<b>");
    let text = d.ok("verify --since HEAD");
    assert!(text.contains("same: sub/b.css\nsame: x.vue\n"), "{text}");
    assert!(
        text.contains("  y.html\n") && !text.contains("a.css"),
        "{text}"
    );

    // What is new, gone or not CSS is not said to be the same.
    d.write("n.css", ".n { top: 0 }");
    d.write("empty.css", "");
    d.write("r.ubis.css", "@recipe r { top: 1px }");
    fs::remove_file(d.0.join("a.css")).unwrap();
    let o = d.run("verify --since HEAD --format json");
    assert_eq!(o.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let files = v["files"].as_array().unwrap().iter();
    let files: Vec<_> = files
        .map(|f| (f["file"].as_str().unwrap(), f["answer"].as_str().unwrap()))
        .collect();
    let want = [
        ("a.css", "undecided"),
        ("empty.css", "same"),
        ("n.css", "undecided"),
        ("r.ubis.css", "undecided"),
        ("sub/b.css", "same"),
        ("x.vue", "same"),
    ];
    assert_eq!(files, want);
    assert_eq!(d.code("verify --since HEAD sub"), 0);
    assert_eq!(d.code("verify --since nope"), 2);
}

/// The rules, the elements and what is not known, each on a line.
fn reached(d: &Dir, args: &str) -> Vec<String> {
    let v: serde_json::Value =
        serde_json::from_str(&d.ok(&format!("impact {args} --format json"))).unwrap();
    let list = |key: &str| v[key].as_array().unwrap().clone();
    let place = |p: &serde_json::Value| {
        let l = &p["location"];
        let sure = if p["possible"].is_null() { "" } else { "?" };
        format!("{}:{}{sure}", l["file"].as_str().unwrap(), l["line"])
    };
    let mut out = Vec::new();
    for r in list("rules") {
        let old = if r["before"] == true { "old " } else { "" };
        let through: Vec<_> = r["through"].as_array().unwrap().iter().collect();
        out.push(
            format!("{old}{} {through:?}", r["rule"].as_str().unwrap())
                .replace('"', "")
                .replace("String(", "")
                .replace(')', ""),
        );
    }
    for e in list("elements") {
        let how: String = [("themselves", '='), ("inside", '>'), ("after", '+')]
            .iter()
            .filter(|(k, _)| e[k] == true)
            .map(|k| k.1)
            .collect();
        let places: Vec<String> = e["places"].as_array().unwrap().iter().map(place).collect();
        out.push(format!(
            "{} {how} {}",
            e["name"].as_str().unwrap(),
            places.join(" ")
        ));
    }
    for u in list("uses") {
        out.push(format!(
            "{} in {}",
            u["name"].as_str().unwrap(),
            place(&u["place"])
        ));
    }
    out.extend(
        list("unknown")
            .iter()
            .map(|u| u.as_str().unwrap().to_string()),
    );
    out
}

#[test]
fn what_a_name_reaches() {
    let d = Dir::new("impact");
    d.write(
        "a.css",
        ":root { --gap: 1px; --wide: calc(2 * var(--gap)) }\n\
         .card { padding: var(--wide) }\n\
         .card > p { margin: 0 }\n\
         .big { @apply card; }\n\
         @keyframes grow { to { width: var(--gap) } }\n\
         .x { animation: grow 1s }\n\
         [data-y] { color: red }\n",
    );
    d.write(
        "m.module.css",
        ".row { composes: card from global; top: 0 }",
    );
    d.write(
        "p.jsx",
        "import s from './m.module.css';\n\
         <b className={s.row} />;\n\
         <b className=\"card\" style={{ top: 'var(--gap)' }} />;\n\
         f('card');\n\
         <b className=\"big\" />;",
    );
    assert_eq!(
        reached(&d, "--gap"),
        [
            ":root [--gap]",
            "@keyframes grow / to [--gap]",
            ".card [--gap, --wide]",
            ".x [--gap, @grow]",
            ".big [--gap, --wide, .card]",
            ".row [--gap, --wide, .card]",
            ".big => p.jsx:5",
            ".card = p.jsx:3 p.jsx:4?",
            ".row => p.jsx:2",
            ".x => ",
            "--gap in p.jsx:3",
        ],
    );
    assert_eq!(
        reached(&d, "a.css:3"),
        [".card > p []", ".card > p.jsx:3 p.jsx:4?"]
    );
    assert_eq!(
        reached(&d, "a.css:7"),
        ["[data-y] []", "`[data-y]` can be any element"]
    );
    assert_eq!(reached(&d, "m.module.css"), [".row []", ".row => p.jsx:2"]);
    for wrong in ["", ".nope", "nope.css", "a.css:99", "--of a.css .card"] {
        assert_eq!(d.code(&format!("impact {wrong}")), 2, "{wrong}");
    }

    // What a change reaches, also by what is gone.
    git(&d, &["init", "-q"]);
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "x"]);
    assert_eq!(reached(&d, "--since HEAD"), [""; 0]);
    let css = d.read("a.css").replace("margin: 0", "margin: 1px");
    let css = css.replace(".big { @apply card; }", "");
    d.write("a.css", &css.replace('\n', "\r\n"));
    fs::remove_file(d.0.join("m.module.css")).unwrap();
    assert_eq!(
        reached(&d, "--since HEAD"),
        [
            "old .card > p []",
            ".card > p []",
            "old .big []",
            "old .row []",
            ".big => p.jsx:5",
            ".card > p.jsx:3 p.jsx:4?",
            ".row => ",
            "m.module.css: the file is gone; all of it counts",
        ]
    );
    assert!(
        d.ok("impact --since HEAD")
            .contains("a.css:3:1 (as it was)  .card > p { margin: 0 }")
    );
}

#[test]
fn doctor_says_what_is_missing() {
    let d = Dir::new("doctor");
    assert_eq!(d.code("doctor"), 1, "nothing to read");
    git(&d, &["init", "-q"]);
    d.write(".gitignore", "dist\nnode_modules");
    d.write("src/x.scss", "$a: 1;");
    d.write("dist/x.css", ".a{top:0}");
    d.write("node_modules/bulma/css/bulma.css", "");
    // Some file systems have coarse times.
    std::thread::sleep(Duration::from_millis(1100));
    d.write(
        "a.module.css",
        ".a{top:0}\n/*# sourceMappingURL=nope.map */",
    );
    d.write(
        "app/package.json",
        r#"{"dependencies":{"bulma":"1","styled-components":"6"},"devDependencies":{"tailwindcss":"4"}}"#,
    );
    let v: serde_json::Value = serde_json::from_str(&d.ok("doctor --format json")).unwrap();
    assert_eq!(v["fine"], true);
    let text = d.ok("doctor");
    for want in [
        "read: 1 CSS file(s), 1 of them CSS Modules",
        "`.scss`: name the CSS it compiles to",
        "`ubis check . dist/x.css` checks what was built",
        "dist/x.css is older than a.module.css",
        "Tailwind makes the CSS",
        "styled-components: styles in scripts are not read",
        "`ubis check . node_modules/bulma/css/bulma.css`",
        "name a source map that cannot be read, such as a.module.css",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    d.write("ubis.config.json", r#"{ "input": ["styles"] }"#);
    let o = d.run("doctor");
    assert_eq!(o.status.code(), Some(1));
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(
        text.contains("problem  styles: there is no such file"),
        "{text}"
    );
    d.write("ubis.config.json", "{");
    assert_eq!(d.code("doctor"), 1);
}

#[test]
fn addresses_of_webpack_are_files() {
    let d = Dir::new("webpack");
    d.write("app/package.json", "{}");
    d.write("app/src/a.css", ".a {\n  colr: red;\n}");
    d.write(
        "app/dist/a.css",
        ".a{colr:red}\n/*# sourceMappingURL=a.css.map*/",
    );
    for (address, want) in [
        ("webpack://name/./src/a.css", "from app/src/a.css:2:3"),
        ("webpack:///./src/a.css?4f2a", "from app/src/a.css:2:3"),
        (
            "webpack://name/./src/b.css",
            "from webpack://name/./src/b.css:2",
        ),
    ] {
        let map = serde_json::json!({
            "version": 3, "sources": [address], "names": [], "mappings": "GACE",
        });
        d.write("app/dist/a.css.map", &map.to_string());
        let text = d.ok("check app/dist/a.css");
        assert!(text.contains(want), "{text}");
    }
}

#[test]
fn output_that_nobody_reads_is_no_panic() {
    let d = Dir::new("pipe");
    d.write(
        "a.css",
        &".a { colr: red }\n@media print { .b { colour: red } }\n".repeat(3000),
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_ubis"))
        .args(["analyze", "a.css", "--format", "json"])
        .current_dir(&d.0)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// What `ubis mcp` answers to these messages, one for each line.
fn mcp(d: &Dir, messages: &str) -> Vec<serde_json::Value> {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_ubis"))
        .arg("mcp")
        .current_dir(&d.0)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(messages.as_bytes()).unwrap();
    drop(input);
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success());
    let text = String::from_utf8(o.stdout).unwrap();
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn agents_get_the_answers_of_the_command_line() {
    let d = Dir::new("mcp");
    d.write("a.css", ".a { colr: red }\n.a { gap: var(--g) }");
    d.write("--strict", "");
    d.write("p.html", "<html><body><p class=\"a\">x</p></body></html>");
    let call = |name: &str, arguments: serde_json::Value| {
        let message = serde_json::json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": name, "arguments": arguments },
        });
        let mut all = mcp(&d, &format!("{message}\n"));
        assert_eq!(all.len(), 1);
        let v = all.remove(0);
        assert_eq!(v["id"], 7);
        let result = &v["result"];
        (
            result["content"][0]["text"].as_str().unwrap().to_string(),
            result["isError"].as_bool().unwrap(),
        )
    };

    let all = mcp(
        &d,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n\
         {\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
         \n\
         {\"jsonrpc\":\"2.0\",\"id\":\"b\",\"method\":\"tools/list\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"resources/list\"}\n\
         {broken\n\
         7\n\
         {\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"compile\"}}\n",
    );
    assert_eq!(all.len(), 6);
    assert_eq!(all[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(all[1]["id"], "b");
    for t in all[1]["result"]["tools"].as_array().unwrap() {
        assert_eq!(t["annotations"]["readOnlyHint"], true);
        assert_eq!(t["inputSchema"]["type"], "object");
    }
    let codes: Vec<_> = all[2..].iter().map(|v| &v["error"]["code"]).collect();
    assert_eq!(codes, [-32601, -32700, -32600, -32602]);

    let (text, bad) = call("check", serde_json::json!({}));
    let same = d.run("check");
    assert!(!bad);
    assert!(text.contains("UB0004"), "{text}");
    for line in String::from_utf8(same.stdout).unwrap().lines() {
        assert!(text.contains(line), "{line}\n{text}");
    }
    let given =
        serde_json::json!({ "property": "gap", "html": "p.html", "css": ["a.css"], "select": "p" });
    let (text, bad) = call("explain", given);
    assert!(!bad && text.contains("wins"), "{text}");
    let (text, bad) = call(
        "preview_rename",
        serde_json::json!({ "old": ".a", "new": ".b" }),
    );
    assert!(!bad && text.contains("+.b { colr: red }"), "{text}");
    let (text, _) = call("preview_fix", serde_json::json!({ "suggested": true }));
    assert!(text.contains("+.a { color: red }"), "{text}");
    assert!(d.read("a.css").starts_with(".a { colr: red }"));

    // An argument is never an option, and nothing outside is read.
    let (text, bad) = call("check", serde_json::json!({ "paths": ["--strict"] }));
    assert!(bad && !text.contains("Usage"), "{text}");
    for (tool, given, want) in [
        (
            "check",
            serde_json::json!({ "paths": ["../x.css"] }),
            "is not in the project",
        ),
        (
            "explain",
            serde_json::json!({ "property": "gap", "html": "/etc/x.html" }),
            "is not in the project",
        ),
        (
            "check",
            serde_json::json!({ "paths": "a.css" }),
            "wrong type",
        ),
        (
            "check",
            serde_json::json!({ "baseline": "a.css" }),
            "no argument",
        ),
        ("explain", serde_json::json!({}), "is missing"),
        (
            "check",
            serde_json::json!({ "since": "--output=x" }),
            "error",
        ),
    ] {
        let (text, bad) = call(tool, given);
        assert!(bad && text.contains(want), "{want}\n{text}");
    }
}
