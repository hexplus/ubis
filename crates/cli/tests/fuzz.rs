//! Broken and hostile input: nothing may panic or take long, and the promises
//! that do not depend on meaning must hold anyway.
//!
//! Deterministic. `FUZZ_SEED=n FUZZ_RUNS=n cargo test --release --test fuzz`
//! tries others; a failure prints the input.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use ubis_analysis::explain::{Element, explain, explain_in, queried_styles};
use ubis_analysis::imports::link;
use ubis_analysis::page::Page;
use ubis_analysis::same::differences;
use ubis_analysis::source_map::Map;
use ubis_analysis::{check, ir};
use ubis_compiler::{Options, Prune, Source, Stylesheets, check_markup, check_split, compile};
use ubis_optimizer::{optimize, validate};
use ubis_project::discover::Found;
use ubis_project::{
    Config,
    fix::{Choice, plan},
    impact::{Start, impact},
    index::Index,
    site,
};
use ubis_syntax::{Environment, Item, Kind, LineIndex, Token, lex, parse};

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }
}

const PIECES: &[&str] = &[
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    ";",
    ":",
    ",",
    "&",
    ".",
    "#",
    "@",
    "!",
    "\\",
    "\"",
    "'",
    "/*",
    "//",
    "/* ubis-ignore UB0004 */",
    "ubis-ignore-file UB0001 UB4002:",
    "*/",
    "<!--",
    "-->",
    "url(",
    "\n",
    "\r\n",
    "\u{c}",
    "\0",
    "\u{feff}",
    "é",
    "🦀",
    "\u{202e}",
    " ",
    "a",
    ".a",
    ".b",
    "#x",
    "p",
    "::before",
    ":hover",
    ":is(",
    ":not(",
    ":where(",
    ":has(",
    ">",
    "+",
    "~",
    "*",
    "|",
    "[x=\"y\" i]",
    "color: red",
    "--v: {a;b}",
    "!important",
    "1e999px",
    "-0",
    "\\31 ",
    "\\0 ",
    "@media print",
    "@layer a",
    "@layer a, b;",
    "@import 'x';",
    "document.createElement(tag)",
    "const el = (tag",
    "el('a')",
    "import { el } from './p';",
    "aria-label=`${",
    "e.className = ",
    "<b className={on ? 'a' : ",
    "classes('a', { t: ",
    "? 'x' :",
    "&& (",
    "@scope (.a) to (",
    ":scope",
    "@media not (",
    "(width <= 1em) or ",
    "@charset \"utf-8\";",
    "@namespace x;",
    "@supports (a: b)",
    "@container c (width > 1px)",
    "@scope (.a) to (.b)",
    "@keyframes k",
    "@font-face",
    "@starting-style",
    "@tokens",
    "@tokens color {--c:red}",
    "@import 'x.ubis.css';",
    "@theme dark (prefers-color-scheme: dark)",
    "@recipe a",
    "@recipe b",
    "@axis t(x, y) default(x);",
    "@axis u(x);",
    "@variant t(x)",
    "@variant t(y) u(x)",
    "@slot s",
    "@slot s {top:0}",
    "@variant t(x) {@slot s {top:1px;&:hover{top:2px}}}",
    "@compose a;",
    "@compose b, a;",
    "@override color;",
    "var(--v)",
    "var(--v, ",
    "--v: var(--w);",
    "--w: var(--v);",
    "<b class=\"a x t:y\">",
    "class=\"a {",
    "className={`a ${",
    "<style>",
    "<style lang=\"scss\">",
    "<p style=\"top:0\">",
    "style='",
    "<p class=\"a b btn\">",
    "@apply a;",
    ":global(.a)",
    "</style>",
    "<",
    "=",
];

fn seeds() -> Vec<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    [
        "fixtures/css/cascade.css",
        "examples/styles/button.ubis.css",
        "examples/styles/layout.ubis.css",
        "examples/html/index.html",
        "examples/react-vite/src/main.tsx",
        "examples/vite-frameworks/src/App.svelte",
    ]
    .iter()
    .map(|f| std::fs::read_to_string(root.join(f)).unwrap_or_else(|e| panic!("{f}: {e}")))
    .collect()
}

fn boundary(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Either pieces at random, or a real file with a few changes.
fn input(r: &mut Random, seeds: &[String]) -> String {
    if r.below(3) == 0 {
        let glue = r.pick(&["", " "]);
        let n = r.below(60);
        return (0..n)
            .map(|_| r.pick(PIECES))
            .collect::<Vec<_>>()
            .join(glue);
    }
    let mut s = seeds[r.below(seeds.len())].clone();
    for _ in 0..=r.below(6) {
        let a = boundary(&s, r.below(s.len() + 1));
        let b = boundary(&s, (a + r.below(40)).min(s.len()));
        match r.below(4) {
            0 => s.insert_str(a, r.pick(PIECES)),
            1 => s.replace_range(a..b, ""),
            2 => {
                let copy = s[a..b].to_string();
                let to = boundary(&s, r.below(s.len() + 1));
                s.insert_str(to, &copy);
            }
            _ => s.truncate(if r.below(4) == 0 { a } else { s.len() }),
        }
    }
    s
}

fn shape(items: &[Item]) -> bool {
    items.iter().all(|i| match i {
        Item::Invalid(_) => false,
        Item::Style(r) => shape(&r.items),
        Item::At(r) => shape(&r.items),
        Item::Declaration(_) => true,
    })
}

fn tiles(src: &str, tokens: &[Token]) {
    let mut at = 0;
    for t in tokens {
        assert_eq!(t.span.start, at, "gap or overlap before {t:?}");
        assert!(src.is_char_boundary(t.span.end), "{t:?}");
        at = t.span.end;
    }
    assert_eq!(at, src.len(), "the end is missing");
    let count = |f: fn(&Kind) -> bool| tokens.iter().filter(|t| f(&t.kind)).count();
    assert_eq!(
        count(|k| matches!(k, Kind::Open(_) | Kind::Function(_))),
        count(|k| matches!(k, Kind::Close(_))),
        "unbalanced"
    );
}

fn check_all(src: &str) {
    let lexed = lex(src);
    if lexed.too_deep.is_empty() {
        tiles(src, &lexed.tokens);
    }
    let source = |path: &str| Source {
        path: path.into(),
        text: src.into(),
    };

    // Findings must be printable: their spans have to fit the source.
    let sources = [source("x.css")];
    for d in &check::analyze(&sources).diagnostics {
        d.render(&sources);
        d.to_json(&sources);
    }

    // The same as itself. Compared with a part of it, nothing breaks.
    let alone = |text: String| {
        let path = "x.css".into();
        link(vec![Source { path, text }], &|_, _| None)
    };
    let whole = alone(src.into());
    if let Ok(found) = differences(&whole, &alone(src.into())) {
        assert!(found.is_empty(), "{found:?}");
    }
    let half = alone(src[..boundary(src, src.len() / 2)].into());
    let _ = (differences(&whole, &half), differences(&half, &whole));

    let sheet = parse(src);
    let mut window = Environment::default();
    window.add("width: 800px").unwrap();
    window.add_container("width: 400px").unwrap();
    window.add_supports("all").unwrap();
    let _ = (
        window.clone().add_container(src),
        window.clone().add_supports(src),
    );
    let ir = ir::build_for(&[(src, &sheet)], &window);
    assert_eq!(ir.decls.len(), ir::build(&[(src, &sheet)]).decls.len());
    let element = |tag: &str, parents| Element {
        tag: Some(tag.into()),
        classes: vec!["a".into(), "btn".into()],
        attrs: vec![("data-x".into(), "y".into())],
        closed: true,
        exact: true,
        parents,
        states: vec![("hover".into(), true)],
        quiet: true,
        ..Element::default()
    };
    let parents = vec![element("div", vec![]); 5];
    for property in ["color", "margin-left", "--x"] {
        explain(&ir, &element("button", parents.clone()), property).answer();
    }
    // The input as a page, as selectors, and as styles of another page.
    let html =
        "<html><body><p class='a'></p><button class='btn a'><i></i></button><i>x</i></body></html>";
    for html in [src, html] {
        let Ok(mut page) = Page::read(html) else {
            continue;
        };
        let _ = (page.select(src), page.state(src), page.select(".btn"));
        page.speak(src);
        queried_styles(&ir, &page);
        explain_in(&ir, page, "color").answer();
    }
    // A project with the input as every kind of file.
    let ours = Source {
        path: "y.css".into(),
        text: ".a{top:0} .b{top:1px} .btn{top:2px;color:red}".into(),
    };
    let user = Source {
        path: "y.jsx".into(),
        text: "import s from './x.module.css';\ns.a; s['é']; s.nowhere;".into(),
    };
    let head = Source {
        path: "z.jsx".into(),
        text: format!("import s from './x.module.css';\n{src}"),
    };
    let mut markup: Vec<Source> = ["x.html", "x.vue", "x.svelte", "x.tsx"].map(source).into();
    markup.extend([user, head]);
    let found = Found {
        css: vec![source("x.css"), source("x.module.css"), ours],
        markup,
        ..Found::default()
    };
    let all = &mut |_: &_, _: &_, _: &_| Choice::Take;
    let p = plan(&found, &Config::default(), &[], all).unwrap();
    p.files.iter().for_each(|f| drop(f.diff()));
    let site = site::check(found, &Config::default()).unwrap();
    for d in &site.diagnostics {
        d.render(&site.sources);
    }

    // Imported from itself, whatever the address.
    let read = |from: &str, _: &str| (from.len() < 3).then(|| source(&format!("{from}x")));
    let linked = link(vec![source("x")], &read);
    ir::build_linked(&linked, &window);

    let o = optimize(src);
    assert_eq!(o.rejected, None, "the verifier refused the optimizer");
    assert_eq!(validate(src, &o.css), Ok(()));
    let again = optimize(&o.css);
    assert_eq!(again.css, o.css, "not finished after one run");

    for legacy in [false, true] {
        let options = Options {
            legacy,
            split: legacy,
            layer: legacy.then(|| "a".into()),
            prune: Some(Prune {
                files: ["p.html", "p.tsx", "p.php"].map(source).into(),
                keep: vec!["a x".into()],
            }),
            out_dir: Some("out".into()),
            ..Options::default()
        };
        let sources = [source("x.ubis.css")];
        let c = compile(&sources, &options);
        c.diagnostics.iter().for_each(|d| {
            d.render(&sources);
        });
        let Some(out) = &c.artifacts else { continue };
        for out in &out.sheets {
            let sheet = parse(&out.css);
            assert!(sheet.unclosed.is_empty(), "unclosed output\n{}", out.css);
            assert!(shape(&sheet.items), "invalid output\n{}", out.css);
        }
        check_split(&c, &[source("x.html"), source("x.tsx")], 0);
    }

    let model = compile(
        &[Source {
            path: "m.ubis.css".into(),
            text: "@recipe a { @axis t(x, y, danger); @variant t(x, y, danger) {} }".into(),
        }],
        &Options::default(),
    );
    for path in ["x.html", "x.tsx"] {
        let files = [source(path)];
        let sheets = Stylesheets {
            css: vec![src],
            complete: true,
        };
        for d in check_markup(&model.model, &model.names, &sheets, &files, 0) {
            d.render(&files);
        }
    }
}

#[test]
fn broken_input_keeps_every_promise() {
    let number = |name: &str, default: u64| {
        std::env::var(name).map_or(default, |v| v.parse().expect("a number"))
    };
    let (seed, runs) = (number("FUZZ_SEED", 1), number("FUZZ_RUNS", 600));
    let seeds = seeds();
    for run in 0..runs {
        let mut r = Random(seed.wrapping_mul(1 << 32).wrapping_add(run));
        let src = input(&mut r, &seeds);
        let start = Instant::now();
        let ok = catch_unwind(AssertUnwindSafe(|| check_all(&src))).is_ok();
        let slow = start.elapsed() > Duration::from_secs(5);
        assert!(
            ok && !slow,
            "seed {seed}, run {run}, slow: {slow}\n{src:?}\n{src}"
        );
    }
}

#[test]
fn broken_source_maps_are_survived() {
    let mut r = Random(7);
    let pieces = [
        "A", "C", "D", "g", "gB", "AAAA", "AACA", "IAEE", "//////D", "+", ",", ";", ";;", "é", "=",
    ];
    let css = ".a{colr:red;é:1}\n.b{\n top:0}\n";
    let texts = [".a {\n colr: red }", "", "é\r\n\r\n.b{"];
    let mut read = 0;
    for _ in 0..20_000 {
        let mappings: String = (0..r.below(12)).map(|_| r.pick(&pieces)).collect();
        let one = format!(
            r#"{{"version":3,"sourceRoot":{},"sources":["a","b"],"mappings":"{mappings}"}}"#,
            r.pick(&["null", "3", "\"/x\""])
        );
        let n = r.pick(&["0", "1", "18446744073709551615", "-1"]);
        let many = format!(
            r#"{{"version":3,"sections":[{{"offset":{{"line":{n},"column":{n}}},"map":{one}}}]}}"#
        );
        for text in [&one, &many] {
            let Some(mut map) = Map::parse(text) else {
                continue;
            };
            read += 1;
            if r.below(2) == 0 {
                map.after_mark();
            }
            let lines = LineIndex::new(css);
            for (at, _) in css.char_indices() {
                let (line, column) = lines.locate(css, at);
                map.source(line, column);
                map.origin(css, &lines, at, None);
                map.origin(css, &lines, at, Some(r.pick(&texts)));
            }
        }
    }
    assert!(read > 1000, "{read}");
    // Nothing on a very long way back.
    let empty = format!(
        r#"{{"version":3,"sources":[],"mappings":"{}"}}"#,
        ",;".repeat(1_000_000)
    );
    let end = "\n".repeat(1_000_000);
    let lines = LineIndex::new(&end);
    let map = Map::parse(&empty).unwrap();
    assert!(map.origin(&end, &lines, end.len(), None).is_none());
}

#[test]
fn repetition_does_not_explode() {
    for piece in PIECES {
        let src = piece.repeat(1000);
        let start = Instant::now();
        check_all(&src);
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{piece:?}: {:?}",
            start.elapsed()
        );
    }
}

/// Renames whatever has a name, and finds as much of the new one.
#[test]
fn names_in_broken_input_can_be_renamed() {
    let seeds = seeds();
    let number = |name: &str, default: u64| {
        std::env::var(name).map_or(default, |v| v.parse().expect("a number"))
    };
    let mut r = Random(number("FUZZ_SEED", 11));
    let runs = number("FUZZ_RUNS", 600);
    let mut renamed = 0;
    for _ in 0..runs {
        let texts: Vec<String> = (0..4).map(|_| input(&mut r, &seeds)).collect();
        let source = |(path, text): (&str, &String)| Source {
            path: path.into(),
            text: text.clone(),
        };
        let css = ["a.css", "b.module.css"].into_iter().zip(&texts);
        let markup = [r.pick(&["x.html", "x.vue", "x.svelte", "x.astro"]), "y.jsx"];
        let found = Found {
            css: css.map(source).collect(),
            markup: markup.into_iter().zip(&texts[2..]).map(source).collect(),
            ..Found::default()
        };
        let index = Index::new(found, &|_| None);
        let files: Vec<Start> = (0..index.sources.len()).map(Start::File).collect();
        impact(&index, &files);
        for (i, s) in index.sources.iter().enumerate() {
            let at = boundary(&s.text, r.below(s.text.len() + 1));
            let Some((symbol, span)) = index.at(i, at) else {
                continue;
            };
            assert!(span.start <= at && at <= span.end);
            let places = index.places(&symbol);
            let starts = [Start::Name(symbol.clone()), Start::Place(i, at)];
            let reached = impact(&index, &starts);
            for r in &reached.rules {
                assert!(index.sources[r.at.source].text.is_char_boundary(r.at.start));
            }
            for p in &places {
                let _ = p.span.of(&index.sources[p.source].text);
                index.rule(p);
            }
            let new = if symbol.written().starts_with("--") {
                "--qq"
            } else {
                "qq"
            };
            let Ok(all) = index.rename(&symbol, new) else {
                continue;
            };
            renamed += 1;
            let sure = all.edits.iter().filter(|e| e.doubt.is_none()).count();
            let mut found = Found::default();
            let files = all.changes(&index);
            for s in &index.sources {
                let mut s = s.clone();
                if let Some(c) = files.iter().find(|c| c.path == s.path) {
                    s.text.clone_from(&c.new);
                }
                if s.path.ends_with(".css") {
                    found.css.push(s);
                } else {
                    found.markup.push(s);
                }
            }
            let after = Index::new(found, &|_| None);
            let name = symbol.written();
            let sigil = &name[..name.len() - name.trim_start_matches(['.', '#', '@']).len()];
            let named = after.named(&format!("{sigil}{new}")).unwrap();
            let same = named.iter().find(|s| after.home(s) == index.home(&symbol));
            let same = same.unwrap_or_else(|| panic!("{name} is lost in {texts:?}"));
            let now = after.places(same);
            let now = now.iter().filter(|p| p.doubt.is_none()).count();
            assert!(now >= sure, "{name}: {sure} became {now} in {texts:?}");
        }
    }
    assert!(renamed > 20, "{renamed}");
}
