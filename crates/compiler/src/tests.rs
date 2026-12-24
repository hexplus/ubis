use super::*;

fn run(css: &str) -> Compilation {
    run_with(css, &Options::default())
}
fn run_with(css: &str, o: &Options) -> Compilation {
    compile(
        &[Source {
            path: "t.ubis.css".into(),
            text: css.into(),
        }],
        o,
    )
}
fn css(src: &str) -> String {
    let c = run(src);
    assert!(c.artifacts.is_some(), "{:#?}", c.diagnostics);
    c.css
}
fn codes(src: &str) -> Vec<&'static str> {
    run(src).diagnostics.iter().map(|d| d.code).collect()
}

const BUTTON: &str = "@recipe button { @axis tone(primary, danger) default(primary); \
    @axis size(sm, md); display: flex; \
    @variant tone(primary) { color: blue; &:hover { color: navy } } \
    @variant tone(danger) { color: red } \
    @variant size(sm) { padding: 1px } @variant size(md) {} \
    &:disabled { opacity: .6 } \
    @media (width > 1px) { gap: 1px; &:focus { gap: 2px } } }";

#[test]
fn emits_native_css() {
    assert_eq!(
        css(BUTTON),
        r#".button {
  display: flex;
}
.button:disabled {
  opacity: .6;
}
@media (width > 1px) {
  .button {
    gap: 1px;
  }
  .button:focus {
    gap: 2px;
  }
}
.button:where(:not(.danger, .tone\:danger)) {
  color: blue;
}
.button:where(:not(.danger, .tone\:danger)):hover {
  color: navy;
}
.button:where(.danger, .tone\:danger) {
  color: red;
}
.button:where(.sm, .size\:sm) {
  padding: 1px;
}
"#
    );
}

#[test]
fn output_is_deterministic_and_plain_css_survives() {
    assert_eq!(css(BUTTON), css(BUTTON));
    let src = "@import url(\"x.css\");\n@layer a, b;\n@keyframes k { to { top: 0 } }\n.x { &:hover { a: b } }\n";
    assert_eq!(css(src), src);
}

#[test]
fn compound_variants_come_last() {
    let out = css("@recipe b { @axis x(p, q) default(p); @axis y(r, s); \
        @variant x(q) y(r) { top: 1px } @variant x(p) {} @variant x(q) { top: 2px } \
        @variant y(r, s) { left: 0 } }");
    let at = |s: &str| {
        out.find(s)
            .unwrap_or_else(|| panic!("{s} missing in {out}"))
    };
    assert!(at("top: 2px") < at(":where(.q, .x\\:q):where(.r, .y\\:r)"));
    at(":where(.r, .y\\:r, .s, .y\\:s)");
}

#[test]
fn themes_redeclare_dependent_tokens() {
    let out = css(
        "@tokens { --a: #111; --b: var(--a); --c: var(--b); --d: 1px } \
        @theme dark (prefers-color-scheme: dark) { --a: #eee }",
    );
    assert!(
        out.contains("@media (prefers-color-scheme: dark) {\n  :root:not([data-ubis-theme]) {")
    );
    let dark = &out[out.find("[data-ubis-theme=\"dark\"]").unwrap()..];
    assert!(
        dark.contains("--a: #eee;\n  --b: var(--a);\n  --c: var(--b);\n}"),
        "{dark}"
    );
}

#[test]
fn contract_errors() {
    for (src, want) in [
        ("@recipe b { @axis t(a, z); @variant t(a) {} }", "UB1104"),
        (
            "@recipe b { @axis t(a); @variant t(z) {} @variant t(a) {} }",
            "UB1102",
        ),
        ("@recipe b { @variant nope(a) {} }", "UB1102"),
        (
            "@recipe b { @axis t(a) default(z); @variant t(a) {} }",
            "UB1106",
        ),
        ("@recipe b {} @recipe b {}", "UB1103"),
        ("@recipe b { @compose nope; }", "UB1107"),
        (
            "@recipe a { @compose b; } @recipe b { @compose a; }",
            "UB1301",
        ),
        (
            "@recipe x {} @recipe y {} @recipe a { @compose x, y; } @recipe b { @compose y, x; }",
            "UB1302",
        ),
        ("@recipe b { & > { top: 0 } }", "UB1105"),
        ("@recipe b { @slot s { @variant t(a) {} } }", "UB1108"),
        (
            "@recipe b { @axis t(a); @slot s {} @variant t(a) { @slot z {} } }",
            "UB1102",
        ),
        (
            "@recipe b { @axis t(a); @slot s {} @variant t(a) { @slot s {} @slot s {} } }",
            "UB1103",
        ),
        (
            "@recipe b { @axis t(a); @slot s {} @variant t(a) { @slot s { > {} } } }",
            "UB1105",
        ),
        ("@recipe b { @keyframes k {} }", "UB1108"),
        ("@import 'x.ubis.css';", "UB1111"),
        ("@recipe B {}", "UB1101"),
        ("@axis t(a);", "UB1101"),
        ("@tokens { color: red }", "UB1101"),
        ("@tokens { --a: 1px; --a: 2px }", "UB1205"),
        ("@tokens { --a: var(--b); --b: var(--a) }", "UB1202"),
        ("@tokens { --a: 1px } @theme t { --z: 1px }", "UB1203"),
        ("@tokens { --a: 1px } @theme t { --a: #fff }", "UB1204"),
        ("@recipe b { color: var(--nope) }", "UB1201"),
        ("@recipe b { color: red", "UB0002"),
        ("@recipe b { color: red } /* x", "UB0002"),
        ("@recipe b { color: red }; @recipe c {}", "UB0001"),
        ("@media print { .a {}; .b {} }", "UB0001"),
    ] {
        assert_eq!(codes(src), [want], "{src}");
    }
}

#[test]
fn misspelled_css_is_a_warning_and_still_compiles() {
    for (src, want) in [
        ("@recipe b { colr: red }", "UB0004"),
        (
            "@recipe b { @axis t(p); @variant t(p) { @slot h { display: flx } } @slot h {} }",
            "UB0005",
        ),
        ("@recipe b { width: 20abc }", "UB0006"),
        ("@recipe b { &:hvoer { top: 0 } }", "UB0007"),
        (".a { colr: red }", "UB0004"),
        ("@meda print {}", "UB0008"),
    ] {
        let c = run(src);
        let got: Vec<_> = c.diagnostics.iter().map(|d| (d.code, d.severity)).collect();
        assert_eq!(got, [(want, Severity::Warning)], "{src}");
        assert!(c.artifacts.is_some());
    }
    // A token has no property that would say what fits.
    assert!(codes("@tokens { --a: banana } @theme t { --a: 20abc }").is_empty());
}

#[test]
fn theme_can_close_a_token_cycle() {
    let c = run("@tokens { --a: 1px; --b: var(--a) } @theme t { --a: var(--b) }");
    assert_eq!(
        c.diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["UB1202"]
    );
    assert!(c.artifacts.is_none());
}

#[test]
fn suggestions() {
    let c = run("@tokens { --color-primary: red } @recipe b { color: var(--color-primry) }");
    assert_eq!(
        c.diagnostics[0].help.as_deref(),
        Some("did you mean `--color-primary`?")
    );
}

/// An example of UB2102.
fn checkout(extra: &str) -> String {
    format!(
        "@recipe dense {{ @axis density(compact, cozy) default(cozy); \
           @variant density(compact) {{ padding-inline-start: 4px }} @variant density(cozy) {{}} }} \
         @recipe action {{ @axis size(md, large) default(md); \
           @variant size(large) {{ padding-inline: 24px }} @variant size(md) {{}} }} \
         @recipe checkout {{ @compose dense, action; {extra} }}"
    )
}

#[test]
fn undeclared_competition_between_composed_recipes() {
    let c = run(&checkout(""));
    let [d] = &c.diagnostics[..] else {
        panic!("{:#?}", c.diagnostics)
    };
    assert_eq!(
        (d.code, d.confidence),
        ("UB2102", ubis_analysis::Confidence::Proven)
    );
    assert!(
        d.notes[0].contains(r#"class="action compact dense large""#),
        "{d:#?}"
    );
    assert!(
        d.notes[1].contains("`action` wins there, by source order"),
        "{d:#?}"
    );
}

#[test]
fn declared_or_moot_competition_is_silent() {
    assert!(codes(&checkout("@override padding-inline;")).is_empty());
    assert!(codes(&checkout("padding-inline: 8px;")).is_empty());
    // Only settled when the composing recipe always applies.
    assert_eq!(
        codes(&checkout("&:hover { padding-inline: 8px }")),
        ["UB2102"]
    );
    assert_eq!(
        codes(&checkout("@override padding-inline, color;")),
        ["UB2103"]
    );
}

#[test]
fn exclusive_variants_do_not_compete() {
    let src = |v: &str| {
        format!(
            "@recipe x {{ @axis s(a, b) default(a); @variant s(a) {{ top: 1px }} @variant s(b) {{}} }} \
             @recipe y {{ @axis s(a, b) default(a); @variant s({v}) {{ top: 2px }} @variant s(a, b) {{}} }} \
             @recipe z {{ @compose x, y; }}"
        )
    };
    assert!(codes(&src("b")).is_empty());
    assert_eq!(codes(&src("a")), ["UB2102"]);
}

#[test]
fn logical_and_physical_writes_are_only_possible_conflicts() {
    let c = run(
        "@recipe x { margin-left: 1px } @recipe y { margin-inline-start: 2px } \
                 @recipe z { @compose x, y; }",
    );
    assert_eq!(c.diagnostics[0].code, "UB2102");
    assert_eq!(
        c.diagnostics[0].confidence,
        ubis_analysis::Confidence::Possible
    );
}

#[test]
fn composed_recipes_are_emitted_first() {
    let out = css("@recipe z { @compose x; top: 1px } @recipe x { top: 2px }");
    assert!(out.find(".x").unwrap() < out.find(".z").unwrap());
    let c = run("@recipe z { @compose x; } @recipe x {}");
    let m = c.artifacts.unwrap().manifest;
    assert_eq!(m["recipes"]["z"]["classes"], serde_json::json!(["x", "z"]));
}

#[test]
fn layer_is_opt_in() {
    let o = Options {
        layer: Some("components".into()),
        ..Options::default()
    };
    let c = run_with(
        "@tokens { --a: 1px } @recipe b { top: 0 } .p { top: 1px }",
        &o,
    );
    let out = c.css;
    assert!(
        out.contains("@layer components {\n  .b {\n    top: 0;\n  }\n}\n.p"),
        "{out}"
    );
}

// --- Class-based variants ---------------------------------------------------

const SPEC: &str = "@recipe button { @axis tone(primary, secondary, danger) default(primary); \
    @axis size(sm, md, lg) default(md); color: black; \
    @variant tone(secondary) { color: gray } @variant tone(danger) { color: white } \
    @variant size(sm) { padding: 1px } @variant size(lg) { padding: 12px 24px } }";

#[test]
fn modifiers_are_scoped_to_the_recipe_and_not_multiplied() {
    let c = run(SPEC);
    assert!(c.diagnostics.is_empty(), "{:#?}", c.diagnostics);
    let out = c.css;
    assert!(
        out.contains(".button:where(.danger, .tone\\:danger) {"),
        "{out}"
    );
    assert_eq!(
        out.matches('{').count(),
        5,
        "one rule per definition: {out}"
    );
    for line in out.lines().filter(|l| l.ends_with('{')) {
        assert!(line.starts_with(".button"), "{line}");
    }
}

#[test]
fn ambiguous_modifiers_need_their_axis() {
    let src = "@recipe b { @axis tone(none, red); @axis edge(none, thin); \
        @variant tone(none) { color: tan } @variant tone(red) {} \
        @variant edge(none) { border: 0 } @variant edge(thin) {} }";
    let c = run(src);
    assert_eq!(c.diagnostics.len(), 1);
    assert_eq!(
        (c.diagnostics[0].code, c.diagnostics[0].severity),
        ("UB1109", Severity::Info)
    );
    let a = c.artifacts.unwrap();
    assert!(c.css.contains(".b:where(.tone\\:none) {"), "{}", c.css);
    assert!(!c.css.contains("(.none"));
    assert_eq!(
        a.manifest["recipes"]["b"]["axes"]["edge"]["values"]["none"]["modifier"],
        "edge:none"
    );
    assert!(
        a.helper_js
            .contains(r#""edge":{"none":"edge:none","thin":"thin"}"#),
        "{}",
        a.helper_js
    );
}

#[test]
fn composed_recipes_can_disagree_about_a_modifier() {
    let c = run(
        "@recipe x { @axis p(on, off) default(on); @variant p(off) { top: 0 } } \
        @recipe y { @axis q(on, off) default(on); @variant q(off) { left: 0 } } \
        @recipe z { @compose x, y; }",
    );
    let codes: Vec<_> = c.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["UB1304", "UB1304"]);
    let m = c.artifacts.unwrap().manifest;
    assert_eq!(
        m["recipes"]["x"]["axes"]["p"]["values"]["off"]["modifier"],
        "off"
    );
    assert_eq!(
        m["recipes"]["z"]["axes"]["p"]["values"]["off"]["modifier"],
        "p:off"
    );
}

#[test]
fn namespace_applies_to_recipes_only() {
    let o = Options {
        namespace: Some("acme".into()),
        ..Options::default()
    };
    let out = run_with(SPEC, &o).css;
    assert!(out.contains(".acme-button:where(.danger, "), "{out}");
}

#[test]
fn legacy_attributes_are_opt_in() {
    assert!(!css(SPEC).contains("data-ubis"));
    let o = Options {
        legacy: true,
        ..Options::default()
    };
    let c = run_with(SPEC, &o);
    assert!(c.diagnostics.is_empty(), "{:#?}", c.diagnostics);
    let out = c.css;
    assert!(out.contains(":is(.button, .ubis-button) {"), "{out}");
    assert!(out.contains("[data-ubis-tone=\"danger\"]"), "{out}");
}

/// Codes for one piece of markup.
fn markup(css: &str, html: &str, o: &Options) -> Vec<&'static str> {
    let c = run_with(css, o);
    let file = [Source {
        path: "x.html".into(),
        text: html.into(),
    }];
    check(&c, &[], false, &file)
        .iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn markup_contracts() {
    let css = format!(
        "{SPEC} @recipe badge {{ @axis tone(danger, calm); @axis edge(none, thin); \
           @axis fill(none, full); @variant tone(danger, calm) {{}} \
           @variant edge(none, thin) {{}} @variant fill(none, full) {{}} }} \
         @recipe icon-button {{ @compose button; }} .dangers {{ top: 0 }}"
    );
    let o = Options::default();
    for (html, want) in [
        ("<b class='button'>", vec![]),
        ("<b class='lg danger button'>", vec![]),
        ("<b class='button danger tone:danger'>", vec![]),
        ("<b class='button primary danger'>", vec!["UB4001"]),
        ("<b class='danger primary button'>", vec!["UB4001"]),
        ("<b class='button lg size:sm'>", vec!["UB4001"]),
        ("<b class='button dnager'>", vec!["UB4002"]),
        ("<b class='button size:huge'>", vec!["UB4002"]),
        ("<b class='badge none'>", vec!["UB4003"]),
        ("<b class='badge edge:none'>", vec![]),
        ("<b class='button badge'>", vec!["UB4004"]),
        ("<b class='icon-button danger'>", vec!["UB4005"]),
        ("<b class='button icon-button danger'>", vec![]),
        ("<b class='button' data-ubis-tone='danger'>", vec!["UB4006"]),
        // Not ours to judge.
        ("<b class='primary danger dnager'>", vec![]),
        (
            "<b class='button mt-4 hover:underline js-save dangers mb xl'>",
            vec![],
        ),
        ("<b class='button' data-id='danger'>", vec![]),
        ("<b class='icon-button' :class='more'>", vec![]),
    ] {
        assert_eq!(markup(&css, html, &o), want, "{html}");
    }
    let legacy = Options {
        legacy: true,
        ..Options::default()
    };
    for (html, want) in [
        ("<b class='ubis-button' data-ubis-tone='danger'>", vec![]),
        ("<b class='button danger' data-ubis-tone='danger'>", vec![]),
        (
            "<b class='button danger' data-ubis-tone='primary'>",
            vec!["UB4006"],
        ),
    ] {
        assert_eq!(markup(&css, html, &legacy), want, "{html}");
    }
}

#[test]
fn a_class_identifies_one_recipe() {
    let legacy = Options {
        legacy: true,
        ..Options::default()
    };
    let namespaced = Options {
        namespace: Some("ubis-x".into()),
        ..legacy.clone()
    };
    let codes = |src: &str, o: &Options| -> Vec<_> {
        let c = run_with(src, o);
        let codes: Vec<_> = c.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(c.artifacts.is_none(), codes.contains(&"UB1110"), "{src}");
        codes
    };
    let pair = "@recipe button { top: 0 } @recipe ubis-button { top: 1px }";
    assert_eq!(codes(pair, &legacy), ["UB1110"]);
    assert!(codes(pair, &Options::default()).is_empty());
    // Also the other way round, when composed, and through a namespace.
    let swapped = "@recipe ubis-b { top: 0 } @recipe b { @compose ubis-b; top: 1px }";
    assert_eq!(codes(swapped, &legacy), ["UB1110"]);
    let x = "@recipe a { top: 0 } @recipe x-a { top: 1px }";
    assert_eq!(codes(x, &namespaced), ["UB1110"]);
    assert!(codes(x, &legacy).is_empty());

    // A modifier may not double as a recipe's legacy class either.
    let value = "@recipe a { @axis t(ubis-b, c); @variant t(ubis-b, c) { top: 0 } } @recipe b {}";
    assert_eq!(codes(value, &legacy), ["UB1109"]);
    assert!(codes(value, &Options::default()).is_empty());
}

fn check(c: &Compilation, external: &[&str], complete: bool, file: &[Source]) -> Vec<Diagnostic> {
    let mut css = vec![c.css.as_str()];
    css.extend(external);
    check_markup(&c.model, &c.names, &Stylesheets { css, complete }, file, 1)
}

#[test]
fn guesses_are_advice_until_every_stylesheet_is_listed() {
    let c = run(SPEC);
    let found = |class: &str, external: &[&str], complete| -> Vec<_> {
        let file = [Source {
            path: "x.vue".into(),
            text: format!("<b class='button {class}'></b><style scoped>.dangers {{}}</style>"),
        }];
        let found = check(&c, external, complete, &file);
        found.iter().map(|d| (d.code, d.severity)).collect()
    };
    let (info, warning) = (("UB4002", Severity::Info), ("UB4002", Severity::Warning));
    for class in ["ranger", "dnager"] {
        assert_eq!(found(class, &[], false), [info], "{class}");
        assert_eq!(found(class, &[], true), [warning], "{class}");
    }
    let site = "@media print { p:has(> .ranger) { top: 0 } } .a { &.dang\\65r2 {} }";
    for complete in [false, true] {
        assert!(found("ranger", &[site], complete).is_empty());
        assert!(found("danger2", &[site], complete).is_empty());
        // Defined in the file's own <style>.
        assert!(found("dangers", &[], complete).is_empty());
        // Nothing like a modifier.
        assert!(found("mt-4 js-save", &[], complete).is_empty());
        // The axis is named, so this is not a guess.
        assert_eq!(found("size:huge", &[], complete), [warning]);
    }
    assert_eq!(found("dnager", &[site], true), [warning]);
}

#[test]
fn escaped_property_names_stay_escaped() {
    let src = r"@tokens { --space-1\.5: 6px } @recipe a { padding: var(--space-1\.5); --o\:x: 1 }";
    let c = run(src);
    assert!(c.diagnostics.is_empty(), "{:#?}", c.diagnostics);
    let out = c.css;
    assert!(out.contains(r"  --space-1\.5: 6px;"), "{out}");
    assert!(out.contains(r"  --o\:x: 1;"), "{out}");
}

#[test]
fn a_statement_at_the_end_of_a_file_is_closed() {
    let file = |path: &str, text: &str| Source {
        path: path.into(),
        text: text.into(),
    };
    let c = compile(
        &[
            file("a.ubis.css", "@layer x, y"),
            file("b.ubis.css", ".b { top: 0 }"),
        ],
        &Options::default(),
    );
    assert_eq!(c.css, "@layer x, y;\n.b { top: 0 }\n");
}

#[test]
fn variants_reach_into_slots() {
    let src = "@recipe c { @axis d(cozy, tight) default(cozy); @slot h { top: 0 } \
        @variant d(tight) { left: 0; @slot h { top: 1px; &:hover { top: 2px } } } }";
    let c = run(src);
    assert!(c.diagnostics.is_empty(), "{:#?}", c.diagnostics);
    let out = c.css;
    let yes = r".c:where(.tight, .d\:tight)";
    let no = r".c:not(:where(.tight, .d\:tight))";
    let slot = format!(
        ".c__h:where({yes} *:not({yes} {no} *), {yes} {no} {yes} *:not({yes} {no} {yes} {no} *))"
    );
    assert_eq!(
        out,
        format!(
            ".c {{\n  --ubis-c-1: 0;\n}}\n.c__h {{\n  top: 0;\n}}\n{yes} {{\n  left: 0;\n}}\n\
             {yes} {{\n  --ubis-c-1: 1;\n}}\n\
             {slot} {{\n  top: 1px;\n}}\n{slot}:hover {{\n  top: 2px;\n}}\n\
             @container style(--ubis-c-1: 1) {{\n  .c__h {{\n    top: 1px;\n  }}\n  \
               .c__h:hover {{\n    top: 2px;\n  }}\n}}\n"
        )
    );
    // Without the additions, what `explain` reads has the same declarations.
    let flat = Options {
        flat_slots: true,
        ..Options::default()
    };
    let flat = run_with(src, &flat);
    let c = run(src);
    let decls = |c: &Compilation| -> Vec<String> {
        let own =
            c.ir.decls
                .iter()
                .filter(|d| !c.extra.contains(&d.span.start));
        own.map(|d| format!("{}:{}", d.name, d.value)).collect()
    };
    assert_eq!(decls(&c), decls(&flat));
    assert_eq!(flat.extra.len(), 0);
}

#[test]
fn slots_need_flags_only_where_a_variant_changes_them() {
    for src in [
        "@recipe c { @axis d(a, b); @slot h { top: 0 } @variant d(a) { left: 0 } @variant d(b) {} }",
        "@recipe c { @axis d(a, b); @slot h { top: 0 } @variant d(a) { @slot h {} } @variant d(b) {} }",
        // Holds for every root.
        "@recipe c { @axis d(a) default(a); @slot h { top: 0 } @variant d(a) { @slot h { top: 1px } } }",
    ] {
        assert!(!run(src).css.contains("--ubis"), "{src}");
    }
}

#[test]
fn slots_do_not_compete_with_the_composed_element() {
    let src = "@recipe a { padding: 8px } \
        @recipe b { @axis t(x) default(x); @slot h { padding: 4px } \
                    @variant t(x) { @slot h { padding: 5px } } } \
        @recipe c { @compose a, b; }";
    assert!(codes(src).is_empty());
}

#[test]
fn declared_types_are_checked() {
    let with = |kind: &str, value: &str| {
        codes(&format!(
            "@tokens {{ --c: #fff; --l: 1px; --any: a b; }} @tokens {kind} {{ --t: {value}; }}"
        ))
    };
    for (kind, value) in [
        ("color", "red"),
        ("color", "Canvas"),
        ("color", "rgb(1 2 3 / 50%)"),
        ("color", "var(--c)"),
        ("color", "var(--any)"),
        ("color", "light-dark(red, blue)"),
        ("color", "var(--none, red)"),
        ("length", "0"),
        ("length", "calc(1px + 2%)"),
        ("length", "var(--l)"),
        ("length", "inherit"),
        ("percentage", "5%"),
        ("time", "200ms"),
    ] {
        assert!(
            with(kind, value).iter().all(|c| *c != "UB1207"),
            "{kind} {value}"
        );
    }
    for (kind, value) in [
        ("color", "rde"),
        ("color", "1px"),
        ("color", "red blue"),
        ("color", "'red'"),
        ("color", "var(--l)"),
        ("length", "red"),
        ("length", "5%"),
        ("length", "1px 2px"),
        ("length", "var(--c)"),
        ("number", "1px"),
        ("time", "1px"),
    ] {
        assert!(with(kind, value).contains(&"UB1207"), "{kind} {value}");
    }
    assert_eq!(codes("@tokens colour { --a: red; }"), ["UB1101"]);
    assert_eq!(
        codes("@tokens color { --a: red; } @theme t { --a: 1px; }"),
        ["UB1207"]
    );
}

#[test]
fn tokens_used_where_their_type_cannot_be() {
    let with = |css: &str| {
        codes(&format!(
            "@tokens {{ --c: #fff; --l: 1px; --c2: var(--c); --x: a; --free: #fff; }} \
             .y {{ --free: 1px }} @recipe r {{ {css} }}"
        ))
    };
    for bad in [
        "padding: var(--c)",
        "margin: 1px var(--c2)",
        "color: var(--l)",
        "border-top-color: var(--l, red)",
        "&:hover { gap: var(--c) }",
    ] {
        assert_eq!(with(bad), ["UB1208"], "{bad}");
    }
    for fine in [
        "padding: var(--l) var(--x)",
        "color: var(--c2)",
        "color: color-mix(in srgb, var(--c) var(--l), red)",
        "border: var(--l) solid var(--c)",
        "padding: var(--free)",
        "--mine: var(--c)",
    ] {
        assert!(with(fine).is_empty(), "{fine}");
    }
}

#[test]
fn imports_of_our_files() {
    let file = |path: &str, text: &str| Source {
        path: path.into(),
        text: text.into(),
    };
    let sources = [
        file("s/tokens.ubis.css", "@tokens { --a: 1px; }"),
        file(
            "s/a.ubis.css",
            "@import './tokens.ubis.css'; @import 'x.css'; @recipe a { top: var(--a) }",
        ),
    ];
    let c = compile(&sources, &Options::default());
    assert!(c.diagnostics.is_empty(), "{:#?}", c.diagnostics);
    let css = c.css;
    assert!(css.starts_with("@import 'x.css';\n:root"), "{css}");
    assert_eq!(codes("@import 'nope.ubis.css';"), ["UB1111"]);
    assert_eq!(codes("@import 't.ubis.css';"), ["UB1112"]);
    let c = compile(
        &[
            sources[0].clone(),
            file("s/b.ubis.css", "@import 'tokens.ubis.css' screen;"),
        ],
        &Options::default(),
    );
    assert_eq!(c.diagnostics[0].code, "UB1108");
}

/// Which recipes share a file: `a b, c`.
fn files(src: &str) -> String {
    let o = Options {
        layer: Some("r".into()),
        split: true,
        ..Options::default()
    };
    let c = run_with(src, &o);
    assert!(c.artifacts.is_some(), "{:#?}", c.diagnostics);
    let groups = c.groups.unwrap();
    let name = |r: usize| c.model.recipes[r].name.as_str();
    let mut out = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for (i, g) in groups.iter().enumerate() {
        out.entry(name(g.unwrap())).or_default().push(name(i));
    }
    let lists: Vec<_> = out.values().map(|l| l.join(" ")).collect();
    lists.join(", ")
}

#[test]
fn split_keeps_together_what_order_connects() {
    let rest = "@recipe b { top: 0; &:hover { top: 1px } @slot s { left: 0 } } \
        @recipe c { top: 0 }";
    let with = |a: &str| files(&format!("@recipe a {{ {a} }} {rest}"));
    for apart in [
        "top: 1px",
        "&:hover { top: 1px }",
        "@slot s { top: 1px; &::before { top: 0 } }",
        // Heavier than anything it can meet.
        "p.x { top: 1px }",
        "> * > * { color: red }",
        ".dark & { top: 1px }",
        "@axis t(x); @variant t(x) { top: 1px; @slot s {} } @slot s {}",
    ] {
        assert_eq!(with(apart), "a, b, c", "{apart}");
    }
    assert_eq!(with("@compose c;"), "a c, b");
    // `.a .b` weighs as much as `.b:hover`, but more than `.c`.
    assert_eq!(with(".b { top: 1px }"), "a b, c");
    // `.a > *` weighs as much as `.b` or `.c`.
    assert_eq!(with("> * { top: 1px }"), "a b c");
    assert_eq!(with(":where(&) .b__s { left: 1px }"), "a b, c");
    assert_eq!(with("> * { inset: 0 !important }"), "a, b, c");
}

#[test]
fn split_files_stand_alone() {
    let src = "@layer reset; @tokens { --a: url(x.png); } .plain { top: 0 } \
        @recipe b { background: url(x.png) }";
    let o = Options {
        layer: Some("r".into()),
        split: true,
        out_dir: Some("out".into()),
        ..Options::default()
    };
    let a = run_with(src, &o).artifacts.unwrap();
    let list: Vec<_> = a
        .sheets
        .iter()
        .map(|s| (s.path.as_str(), s.css.as_str()))
        .collect();
    assert_eq!(
        list,
        [
            (
                "ubis.css",
                "@layer reset;\n@layer r;\n:root {\n  --a: url(\"../x.png\");\n}\n.plain { top: 0 }\n"
            ),
            (
                "recipes/b.css",
                "@layer reset;\n@layer r {\n  .b {\n    background: url(\"../../x.png\");\n  }\n}\n"
            ),
        ]
    );
    assert_eq!(
        a.modules,
        [("recipes/b.js".into(), "import \"./b.css\";\n".into())]
    );
    assert_eq!(a.manifest["recipes"]["b"]["file"], "recipes/b.css");
    for bad in [
        "@import 'x.css';",
        "@layer r { .x { top: 0 } }",
        "@media print { @layer r { .x { top: 0 } } }",
    ] {
        let c = run_with(bad, &o);
        assert_eq!(c.diagnostics[0].code, "UB1401", "{bad}");
    }
    assert!(
        run_with("@layer r.x, q { .x { top: 0 } }", &o)
            .diagnostics
            .iter()
            .all(|d| d.code != "UB1401")
    );
}

#[test]
fn split_reports_elements_that_need_an_order() {
    let src = "@recipe a { @axis t(x, y); top: 0; @variant t(x) { left: 0 } @variant t(y) {} } \
        @recipe b { @slot s { top: 1px } @slot n { left: 1px } @slot m { top: 0 } }";
    let found = |html: &str, split| {
        let o = Options {
            layer: Some("r".into()),
            split,
            ..Options::default()
        };
        let file = Source {
            path: "x.html".into(),
            text: html.into(),
        };
        check_split(&run_with(src, &o), &[file], 1).len()
    };
    assert_eq!(found("<b class='a b__s'>", true), 1);
    assert_eq!(found("<b class='a b__s'>", false), 0);
    assert_eq!(found("<b class='a b__n'>", true), 0, "only with x");
    assert_eq!(found("<b class='a x b__n'>", true), 1);
    assert_eq!(
        found(
            "<b class='a' :class='q'><b class='a b__n' :class='q'>",
            true
        ),
        1
    );
    assert_eq!(found("<b class='a b__m'>", true), 0, "both say the same");
    assert_eq!(found("<b class='b__n b__s'>", true), 0);
}

#[test]
fn pruned_variants_leave_no_rules() {
    let src = "@recipe b { @axis t(p, q, s) default(p); @axis u(k, l) default(k); top: 0; \
        @variant t(p) { left: 0 } @variant t(q) { left: 1px } @variant t(q, s) { left: 2px } \
        @variant t(q) u(k) { left: 3px } @variant t(s) u(l) { left: 4px } } @recipe gone { top: 0 }";
    let o = Options {
        prune: Some(Prune {
            files: vec![Source {
                path: "x.html".into(),
                text: "<i class='b s'>".into(),
            }],
            keep: Vec::new(),
        }),
        ..Options::default()
    };
    let c = run_with(src, &o);
    let out = &c.artifacts.as_ref().unwrap().sheets[0].css;
    // The selectors stay as they were: the default still excludes `q`.
    assert_eq!(
        *out,
        ".b {\n  top: 0;\n}\n\
         .b:where(:not(.q, .t\\:q, .s, .t\\:s)) {\n  left: 0;\n}\n\
         .b:where(.q, .t\\:q, .s, .t\\:s) {\n  left: 2px;\n}\n"
    );
    assert!(c.css.contains(".gone"), "the analysis covers all of it");
}

#[test]
fn classes_that_depend_on_conditions() {
    let c = run(
        "@recipe btn { @axis tone(plain, danger, quiet) default(plain); \
         @variant tone(danger) { top: 0 } @variant tone(quiet) { top: 1px } } @recipe card {}",
    );
    let found = |class: &str| -> Vec<_> {
        let file = [Source {
            path: "x.tsx".into(),
            text: format!("<b className={{{class}}} />"),
        }];
        let found = check(&c, &[], true, &file);
        found.iter().map(|d| (d.code, d.severity)).collect()
    };
    for fine in [
        "`btn ${on ? 'danger' : 'quiet'}`",
        "clsx('btn', on && 'danger', !on && 'quiet')",
        "clsx('btn', { danger: t === 'a', quiet: t === 'b' })",
        "on ? 'btn' : 'card'",
        "`btn ${tone}`",
        "f('btn danger quiet')",
    ] {
        assert!(found(fine).is_empty(), "{fine} {:?}", found(fine));
    }
    // Certain as soon as the condition holds, and only possible with two.
    let (error, info) = (("UB4001", Severity::Error), ("UB4001", Severity::Info));
    assert_eq!(found("clsx('btn danger', on && 'quiet')"), [error]);
    assert_eq!(
        found("clsx('btn', on && 'danger', on && x && 'quiet')"),
        [error]
    );
    assert_eq!(found("clsx('btn', { danger: a, quiet: b })"), [info]);
    assert_eq!(
        found("clsx('btn', on && 'dangre')"),
        [("UB4002", Severity::Warning)]
    );
    assert_eq!(
        found("clsx('btn', 'card')"),
        [("UB4004", Severity::Warning)]
    );
}
