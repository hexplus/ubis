# Tracker

What is done, what is not, and how it was checked. Why in this order: [plan](IMPLEMENTATION_PLAN.md). What was wrong:
[gaps](GAP_ANALYSIS.md). Where it started: [baseline](BASELINE.md).

A state is one of NOT_STARTED, IN_PROGRESS, IMPLEMENTED, VERIFIED, BLOCKED and DEFERRED. VERIFIED means that the
acceptance criteria were checked, and the evidence says how. Evidence is from 24 December 2026, on the machine of the
baseline.

Priorities follow the [plan](IMPLEMENTATION_PLAN.md): **P0** is correctness and correction for any CSS, **P1** debugging,
integration and daily use, **P2** advanced work, **P3** the language of recipes.

| Task | Priority | What | Depends on | State |
| --- | --- | --- | --- | --- |
| [C1](#c1-slots-follow-the-nearest-recipe) | P0 | Slots follow the nearest recipe | | VERIFIED |
| [C2](#c2-css-that-browsers-do-not-know) | P0 | CSS that browsers do not know is reported | | VERIFIED |
| [C3](#c3-explain-and-invalid-declarations) | P0 | `explain` and invalid declarations | C2 | VERIFIED |
| [C4](#c4-imports) | P0 | Imports in `analyze` and `externalCss` | | VERIFIED |
| [C5](#c5-findings-can-be-suppressed) | P0 | Findings can be suppressed | | VERIFIED |
| [U1](#u1-check-any-project) | P0 | `ubis check` for any project | C4 | VERIFIED |
| [U2](#u2-classes-without-effect) | P0 | Classes without effect | U1 | VERIFIED |
| [U3](#u3-validation-beyond-declarations) | P0 | Validation beyond declarations | C2 | VERIFIED |
| [X1](#x1-corrections) | P0 | `ubis fix` | U1 | VERIFIED |
| [P1](#p1-explain-any-page) | P1 | `explain` for any page | | VERIFIED |
| [I1](#i1-only-new-findings) | P1 | Only new findings fail in CI | U1 | VERIFIED |
| [T1](#t1-source-maps) | P1 | Source maps as input | U1 | VERIFIED |
| [T2](#t2-tailwind-and-bootstrap) | P1 | Tailwind and Bootstrap | U2 | VERIFIED |
| [T3](#t3-css-modules) | P1 | CSS Modules | U1 | VERIFIED |
| [D1](#d1-editors) | P1 | Editors: ordinary CSS, references, renaming | U1, X1 | VERIFIED |
| [S1](#s1-class-expressions-in-check) | P1 | Class expressions in `check` | | VERIFIED |
| [E1](#e1-sarif) | P1 | SARIF | | VERIFIED |
| [E3](#e3-a-first-release) | P1 | A first release | | BLOCKED |
| [V1](#v1-comparison-and-corpus) | P1 | Comparison and corpus | | VERIFIED |
| [V2](#v2-independent-review) | P1 | Independent review of everything above | all | IN_PROGRESS |
| [M1](#m1-what-ubis-says-it-is) | P1 | What Ubis says it is | V1 | VERIFIED |
| [D2](#d2-impact-of-a-change) | P2 | Impact of a change | U1 | VERIFIED |
| [S2](#s2-a-graph-of-what-uses-what) | P2 | A graph of what uses what | | DEFERRED |
| [F1](#f1-a-cache-between-runs) | P2 | A cache between runs | | DEFERRED |
| [E2](#e2-other-build-tools) | P2 | Build tools other than Vite | | VERIFIED |
| [E4](#e4-mcp-server) | P2 | MCP server | D2 | VERIFIED |
| [S3](#s3-unused-tokens-and-keyframes) | P3 | Unused tokens and keyframes in recipes | S2 | DEFERRED |

## U1: Check any project

- **Description:** `ubis check [PATHS]` reads CSS, styles in components and `style` attributes, and classes in markup,
  without configuration, and says what it did not read.
- **Accepted when:** public projects can be checked as they are, and what is reported there is right.
- **Source:** `crates/project/src/discover.rs`, `site.rs`, `crates/markup/src/embedded.rs`
- **Tests:** `any_project_can_be_checked`, `findings_in_some_directories_are_left_out` and
  `a_project_with_recipes_is_checked_as_a_whole` in `crates/cli/tests/cli.rs`; `settings_for_ordinary_css` in `lsp.rs`; `crates/cli/tests/fuzz.rs`
- **Evidence:** Tried on nine public repositories: AdminLTE, SB Admin 2, HTML5 Boilerplate, Starlight, VitePress,
  Excalidraw, Taxonomy, RealWorld for Svelte and the documentation of Bluesky. Six warnings in all, each looked at by
  hand: an invalid `animation-timing-function`, two repeated declarations, and a class without effect in three places.
  All are real. Between 0.07 and 0.6 s for each.
- **Remaining:** Sass and Less are not read. `exclude` takes paths, and no patterns.

## U2: Classes without effect

- **Description:** UB5001: nothing is left of a class, because other classes of the element win.
- **Accepted when:** on random pages, taking away a reported class changes nothing in any engine.
- **Source:** `crates/analysis/src/effects.rs`, `crates/project/src/site.rs`
- **Tests:** `tests/browser/effects.test.mjs`; the tests in `effects.rs`
- **Evidence:** About 740 reported classes in each run; none changed a computed style, with four seeds. The first version
  failed this test: it took the order of layers from another stylesheet.
- **Remaining:** How many such classes are missed is not measured. Nested selectors with `&` are left alone.

## U3: Validation beyond declarations

- **Description:** Media and container queries, `@supports`, selectors of keyframes, `@property`, at-rules in the wrong
  place (UB0011 to UB0014), and animations that no `@keyframes` defines (UB3006).
- **Accepted when:** nothing that a tested browser accepts is reported.
- **Source:** `crates/analysis/src/conditions.rs`, `at_rules.rs`, `check.rs`; `tools/gen-validity.mjs`
- **Tests:** `tests/browser/conditions.test.mjs`; the tests in `conditions.rs` and `check.rs`
- **Evidence:** About 24,000 random conditions, keyframes and at-rules in each run, with six seeds: none that a browser
  understands was reported. Of the media queries that none understands, about 95% are reported. No finding in the published
  packages that were tried.
- **Remaining:** The initial value of `@property` is not compared with its syntax. Descriptors of `@font-face` and `@page`
  are not checked. A feature that one of the three browsers has is accepted, unless the project
  names its browsers (UB0015). Old versions are no targets.

## X1: Corrections

- **Description:** `ubis fix`: edits with a class, shown as a diff, checked, and written only if nothing else changed.
- **Accepted when:** what is called safe changes no computed style on random pages, and no correction adds a finding.
- **Source:** `crates/project/src/fix.rs`, `crates/cli/src/fix.rs`; `correction` in `crates/analysis/src/diagnostic.rs`
- **Tests:** `tests/browser/fix.test.mjs`; `corrections_that_change_nothing_are_made` and
  `corrections_that_make_it_worse_are_refused` in `crates/cli/tests/cli.rs`; `crates/cli/tests/fuzz.rs`
- **Evidence:** Four seeds with 250 stylesheets each, some of them broken: 664 to 705 safe corrections in each run, and no
  computed style changed in three engines. The same comparison does see what suggested corrections change. The diffs,
  applied with `git apply`, give the same files. Page by page, no run left as many warnings as before.
- **Remaining:** Repetitions in nested rules are not proven, so they are only listed. How often a suggested correction is
  what the author meant is not measured.

## P1: Explain any page

- **Description:** Take the stylesheets from the page, resolve custom properties, and say what is inherited.
- **Accepted when:** answers agree with browsers on random pages.
- **Source:** `crates/analysis/src/value.rs`, `explain.rs`, `page.rs`; `crates/project/src/page.rs`;
  `tools/gen-inheritance.mjs`, which asks browsers what is inherited and what their own styles set
- **Tests:** `tests/browser/value.test.mjs`; `explaining_a_page_with_its_own_styles` in `crates/cli/tests/cli.rs`; the
  tests in `value.rs`
- **Evidence:** 45 random pages in each run, with linked, imported and embedded stylesheets, layers, `style` attributes
  and custom properties: about 1,440 values, compared in three engines, with sixteen seeds. No answer was wrong. About one
  in ten stays open. The comparison found two mistakes on the way: a missing custom property inside of another one
  is not inherited, and the initial value is not the browser's default.
- **Remaining:** Pages that a framework builds have to be saved as HTML first. `@property`, `revert` and `attr()` are not
  followed. Recipes have no value yet.

## I1: Only new findings

- **Description:** `ubis check --baseline FILE` and `--since COMMIT` compare with a file of known findings, or with
  another commit. All files are checked in both cases.
- **Accepted when:** an old finding never fails a run, also after lines have moved, and a new one does.
- **Source:** `crates/project/src/known.rs`, `past` in `discover.rs`
- **Tests:** `known_findings_in_a_file`, `known_findings_of_another_commit` and
  `a_change_in_one_file_is_a_finding_in_another` in `crates/cli/tests/cli.rs`; the tests in `known.rs`
- **Evidence:** On AdminLTE, all 56 findings are known compared with the same commit, and a mistake in a new file is the
  only one shown. The first version compared an imported file that was not named with the wrong commit; the tests found it.
- **Remaining:** Files that got a new name are not recognized. Tried with git on Windows only.

## T1: Source maps

- **Description:** Findings in generated CSS name the place in Sass, Less or other source.
- **Accepted when:** places are right for the output of the real compilers.
- **Source:** `crates/analysis/src/source_map.rs`, `crates/project/src/origins.rs`
- **Tests:** `tests/browser/maps.test.mjs`; `findings_in_generated_css_name_the_source` in `crates/cli/tests/cli.rs`;
  `broken_source_maps_are_survived` in `crates/cli/tests/fuzz.rs`; the tests in `source_map.rs`
- **Evidence:** 40 random files for each of Sass, Sass compressed, Less, PostCSS, Lightning CSS and Tailwind 4, with six
  seeds: about 4,700 places in each run, and none was wrong. All were exact for Sass, Less, PostCSS and Tailwind; about
  four in five for compressed Sass, and half for Lightning CSS, which records only rules. The comparison found three
  mistakes on the way: Sass counts the byte order mark, Lightning CSS seems to count columns in bytes, and Tailwind gives
  several places for one.
- **Remaining:** A source that was itself generated is not followed further.

## T2: Tailwind and Bootstrap

- **Description:** Markup with their classes, judged by the CSS they produce.
- **Accepted when:** tests with the published packages find conflicts and leave responsive and state variants alone.
- **Source:** `crates/analysis/src/effects.rs`, `crates/project/src/site.rs`
- **Tests:** `tests/browser/utilities.test.mjs`; `every_place_of_a_class_without_effect` in `crates/cli/tests/cli.rs`
- **Evidence:** The CSS is made by the published Tailwind 4 and 3, and taken from Bootstrap 5, also minified. In each run,
  130 to 190 classes were reported on random elements, with six seeds. None changed a computed style when it was taken
  away, in three engines, at four widths, in light and dark, and with `:hover` and `:focus` on. Pairs that people write on
  purpose, such as `p-4 md:p-8`, `px-2 p-4`, `hidden md:flex` and `btn btn-primary`, are not reported.
- **Remaining:** Classes that style children through nested selectors, such as `space-x-2` of Tailwind 4, are left alone.
  How many useless classes are missed is not measured. Plugins of Tailwind were not tried.

## T3: CSS Modules

- **Description:** `:global`, `:local`, `composes` and `@value` in ordinary files, and classes used as `styles.name`.
- **Accepted when:** the output of the real compiler and Ubis agree about which names there are.
- **Source:** `crates/project/src/modules.rs`, `crates/markup/src/values/modules.rs`
- **Tests:** `tests/browser/modules.test.mjs`; the tests in `modules.rs`; `crates/cli/tests/fuzz.rs`
- **Evidence:** On about 390 random modules in each run, with five seeds, UB5002 is reported for exactly the names that
  postcss-modules does not export, about 2,800 of them. Another variable of the same name is left alone. In the documentation of Bluesky, a
  public project with 11 modules, it finds four names, and a search confirms that no stylesheet has them. In Excalidraw,
  with two modules, it finds none.
- **Remaining:** Classes that no script uses, `styles[name]`, destructuring, `$style` in Vue, and `.module.scss`.

## C1: Slots follow the nearest recipe

- **Description:** With recipes nested in themselves, a slot could take the variant of an outer one.
- **Accepted when:** random trees up to nine levels deep have the right variant in each engine.
- **Source:** `crates/compiler/src/names.rs` (`slot_when`, `flag`), `crates/compiler/src/emit.rs`
- **Tests:** `tests/browser/variants.test.mjs`; `variants_reach_into_slots` and
  `slots_need_flags_only_where_a_variant_changes_them` in `crates/compiler/src/tests.rs`;
  `explain_finds_slots_in_deeply_nested_recipes` in `crates/cli/tests/cli.rs`
- **Evidence:** 465 wrong slots in each browser before; none in 3,422 for each way of compiling after.
- **Remaining:** Browsers without style queries are right only up to a depth, and use no variant beyond it. Output grows where
  variants change slots: 1.8 times if all do. See [ADR 5](../adr/0005-slot-variants.md) and
  [measurements](../benchmarks.md#variants-that-change-a-slot).

## C2: CSS that browsers do not know

- **Description:** Report misspelled properties, values, units, selectors and at-rules (UB0004 to UB0008).
- **Accepted when:** nothing that a tested browser accepts is reported, for random declarations and for published CSS.
- **Source:** `validity.rs`, `grammar.rs` and their data in `crates/analysis/src/`; `tools/gen-validity.mjs`,
  `tools/gen-grammar.mjs`
- **Tests:** `tests/browser/validity.test.mjs`; the tests in `validity.rs`; `misspelled_css_is_a_warning_and_still_compiles`
- **Evidence:** About 72,000 declarations in each run, with several seeds. None of those accepted was reported. The same for
  the published CSS of 53 packages. Of mistakes made in it, over 99% are [found](../evaluation.md).
- **Remaining:** About 63% of the random declarations that browsers drop are reported. The tables have to be generated again
  for new browsers. See [ADR 9](../adr/0009-validity-from-browsers.md).

## C3: `explain` and invalid declarations

- **Description:** A declaration that browsers skip was named as the winner.
- **Accepted when:** it does not win where that is certain, and is marked where it is not.
- **Source:** `crates/analysis/src/explain.rs`, `accepted` in `validity.rs`
- **Tests:** `explain_does_not_let_invalid_values_win` in `crates/cli/tests/cli.rs`; `tests/browser/explain.test.mjs`
- **Evidence:** The tests above pass.
- **Remaining:** Only as good as C2: an invalid value that is not noticed can still be named.

## C4: Imports

- **Description:** `analyze` and `externalCss` follow local `@import`, as `explain` does. An `@import` that browsers
  ignore is reported (UB3005).
- **Accepted when:** findings in imported files have their own places, and a file imported twice is reported once.
- **Source:** `crates/analysis/src/check.rs`, `ir.rs`, `crates/project/src/lib.rs`, `with_imports` in `crates/cli/src/main.rs`
- **Tests:** `analyze_follows_imports`, `a_file_imported_twice_is_reported_once` and
  `external_css_includes_what_it_imports` in `crates/cli/tests/cli.rs`
- **Evidence:** The tests above pass.
- **Remaining:** Web addresses are not loaded. An import can name a file outside the project; see
  [the risks](RISK_REGISTER.md).

## C5: Findings can be suppressed

- **Description:** Turn a finding off at one place, with a reason, and set the severity of a code for a project.
- **Accepted when:** the command line and editors agree, a suppression that does nothing is reported, and errors that stop
  compilation cannot be hidden.
- **Source:** `crates/analysis/src/suppress.rs`, `codes.rs`, `crates/project/src/config.rs`, `actions` in `crates/lsp/src/lib.rs`
- **Tests:** the tests in `suppress.rs`; `findings_can_be_ignored` in `crates/cli/tests/cli.rs`; `ignoring_a_finding` in
  `crates/cli/tests/lsp.rs`; `crates/cli/tests/fuzz.rs`
- **Evidence:** The tests above pass. They check that ignoring one place leaves the others, that a comment without effect is
  reported, and that errors of the compiler stay. The list of codes is compared with the documentation.
- **Remaining:** In markup, editors do not offer to write the comment.

## S1: Class expressions in `check`

- **Description:** Judge classes that expressions put together: conditions, templates, lists, and functions such as `clsx`.
- **Accepted when:** no certain finding for classes that are never on an element together.
- **Source:** `crates/markup/src/values/classes.rs`, `crates/compiler/src/markup.rs`
- **Tests:** the tests in `classes.rs`; `classes_that_depend_on_conditions` in `crates/compiler/src/tests.rs`
- **Evidence:** The tests above pass. No findings in the examples and in the stress project.
- **Remaining:** Variables are not followed.

## S2: A graph of what uses what

- **Description:** Recipes, variants, slots, tokens, files and markup, and what connects them.
- **Accepted when:** it is built from the maps that exist, and its size grows with the input and not its square.
- **Source:** `crates/project/src/index.rs`, `impact.rs`
- **Evidence:** The questions that a graph was meant for are answered without one, from an index of names: what depends on a
  class, a custom property, an animation, a rule, a file or a change ([D2](#d2-impact-of-a-change)), and where a name is
  used ([D1](#d1-editors)).
- **Remaining:** Recipes are not in the index. Deferred until somebody needs that, or the graph itself as output.

## S3: Unused tokens and keyframes

- **Description:** Report them; leave them out with `prune` only if no script can use them.
- **Accepted when:** random projects look the same with and without `prune`.
- **Source:** `crates/compiler/src/`
- **Tests, evidence:** none.
- **Remaining:** everything. Deferred: it is about recipes only, and what any CSS needs comes first.

## F1: A cache between runs

- **Description:** Do not repeat work for files that did not change.
- **Accepted when:** output is identical with and without it after random edits, and it is measurably faster.
- **Source:** `files::each` in `crates/project/src/files.rs`, `Styles` in `site.rs`
- **Evidence:** Measured first: 20,000 files took 7.6 s, and more than half of it was repeated or waited for within one
  run. Reading by several threads and remembering answers about classes makes it 3.7 s, with the same output in eleven
  projects. What a cache on disk could save on top is small; [ADR 10](../adr/0010-no-cache.md).
- **Remaining:** Deferred until there is a project for which this is too slow.

## D1: Editors

- **Description:** Findings, corrections, hover and navigation in ordinary CSS; references and renaming.
- **Accepted when:** renaming changes each certain use, and says which uses it cannot be certain of.
- **Source:** `crates/project/src/index.rs`, `crates/lsp/src/names.rs`, `sites.rs`, `crates/cli/src/rename.rs`,
  `editors/vscode`
- **Tests:** `tests/browser/rename.test.mjs`; `ordinary_css_without_a_configuration`, `names_in_ordinary_files` and
  `an_editor_that_asks_about_doubts` in `crates/cli/tests/lsp.rs`; `names_in_broken_input_can_be_renamed` in
  `crates/cli/tests/fuzz.rs`; the tests in `index.rs`; `npm test` in `editors/vscode`
- **Evidence:** About 200 names in random pages with scripts in each run, with seven seeds: wherever a page looked
  different after renaming in one of three engines, the command had listed a doubt. The comparison found that
  `[class~="x"]` was not read. In VitePress, `--vp-nav-height` is changed in the 32 places that a search finds. The test
  in VS Code found that a correction from an old finding could edit the wrong place; now it is not offered.
- **Remaining:** Recipes cannot be renamed. `$style` in Vue is not followed. Only VS Code was tried.

## D2: Impact of a change

- **Description:** Commands that say whether a change keeps all styles, and what a name or file affects.
- **Accepted when:** answers name what is unknown.
- **Source:** `crates/analysis/src/same.rs`, `crates/project/src/verify.rs`, `impact.rs`, `crates/cli/src/verify.rs`,
  `impact.rs`
- **Tests:** `tests/browser/verify.test.mjs`, `impact.test.mjs`; the tests in `same.rs`; `a_changed_stylesheet_is_compared` and
  `everything_since_a_commit_is_compared` and `what_a_name_reaches` in `crates/cli/tests/cli.rs`;
  `crates/cli/tests/fuzz.rs`
- **Evidence:** With 34 seeds, about 600 random changes each that `ubis verify` calls the same look the same in three
  engines. The comparison found that the kernel knew the specificity of `&` with a pseudo-element wrongly, and that
  `revert-rule` depends on how rules are divided. What `ubis optimize` makes of Bootstrap, Bulma, Semantic UI,
  Foundation, Animate.css, Materialize, KaTeX and Milligram is proven to be the same, in 0.05 to 0.25 seconds.
  With 40 seeds of 250 random pages each, every element that looks different after one declaration changed is in the
  answer of `ubis impact`, or the answer says that something is not known, which is the case for about one in 40. The
  first runs found that an animation can set what is inherited. An answer takes 0.1 s in VitePress and 0.8 to 1.8 s in
  AdminLTE.
  `ubis doctor` was tried on four of the public projects: it names the Sass, Less and Tailwind that is not read.
- **Remaining:** Recipes are not followed.

## E1: SARIF

- **Description:** `--format sarif`, for GitHub and other services.
- **Accepted when:** output is valid for the published schema, with places and stable codes.
- **Source:** `crates/cli/src/report.rs`
- **Tests:** `sarif_and_markdown` in `crates/cli/tests/cli.rs`
- **Evidence:** The output for a small file and for Bulma, with 206 findings, is valid for the schema of SARIF 2.1.0 at
  json.schemastore.org.
- **Remaining:** It was not uploaded to GitHub.

## E2: Other build tools

- **Description:** Try the command line with build tools other than Vite, and write adapters where that is not enough.
- **Accepted when:** an example with each is built by the browser tests.
- **Source:** `examples/bundlers`; addresses of webpack in `crates/project/src/origins.rs`
- **Tests:** `tests/browser/bundlers.test.mjs`; `addresses_of_webpack_are_files` in `crates/cli/tests/cli.rs`
- **Evidence:** One page, built and minified by webpack, Rspack, esbuild and PostCSS with cssnano, looks and reacts the
  same in three engines. No adapter was needed. Findings in the output of each name the file that somebody wrote.
  `ubis verify` proves the output of webpack to be the same as its input; the others write shorthands or
  numbers in another way, which it does not compare.
- **Remaining:** Parcel did not run. The dev servers of these tools were not tried.

## E3: A first release

- **Description:** Publish the packages and the extension.
- **Accepted when:** a new project can install Ubis by following the README.
- **Source:** `packages/`, `tools/`, [releasing](../releasing.md)
- **Tests, evidence:** none yet.
- **Remaining:** Blocked by decisions of the owner: names, accounts and permission to publish.

## E4: MCP server

- **Description:** `explain`, `check` and D2 as tools for agents.
- **Accepted when:** it gives the same answers as the command line and reads only the project.
- **Source:** `crates/cli/src/mcp.rs`, [agents](../agents.md)
- **Tests:** `agents_get_the_answers_of_the_command_line` in `crates/cli/tests/cli.rs`
- **Evidence:** Each tool runs the command itself, so there is no second way to an answer. The client of the official
  TypeScript SDK 1.32 lists and calls the tools. Paths outside of the project are refused, and no argument can become an
  option.
- **Remaining:** It was not tried with a particular agent.

## V1: Comparison and corpus

- **Description:** Mistakes found and correct CSS reported in published stylesheets, by Ubis and five other tools.
- **Accepted when:** anyone can run the comparison again, and it shows where Ubis is worse.
- **Source:** `tests/evaluation/evaluate.mjs`
- **Evidence:** [Evaluation](../evaluation.md): 99.4% of 6,699 mistakes in packages that were not used to improve Ubis, and
  none of 13,403 correct things reported. Stylelint finds more in three of the fourteen kinds. Looking at what was missed
  led to the grammars of C2.
- **Remaining:** Browsers decide, and no person. Findings about classes, conflicts and repetition are not part of it, nor are
  whole projects built with other tools.

## M1: What Ubis says it is

- **Description:** The documents begin with a project as it is, and present recipes as an option.
- **Accepted when:** the first example is the analysis of an existing project, and there is an answer to: how do I find,
  correct, understand, integrate and prevent, and what do recipes add.
- **Source:** `README.md`, `llms.txt`, [vision](../vision.md), [architecture](../architecture.md), [what the answers
  mean](../confidence.md), [integration](../integration.md), [compatibility](COMPATIBILITY_MATRIX.md)
- **Evidence:** The output in the README comes from the program, on a small project. All links between documents were
  checked.
- **Remaining:** Nobody else has read them.

## V2: Independent review

- **Description:** Review the finished work again without trusting it, and try it on a real project.
- **Accepted when:** what it finds is fixed or listed as a limit.
- **Source:** all.
- **Tests, evidence:** An agent that did not write the code compared the claims of `check`, `fix`, `optimize`, `verify`,
  `explain`, `rename` and `impact` with three browsers, on cases of its own. It found 15 kinds of mistakes, and all of
  them are fixed: declarations directly in `@scope`; text in `<textarea>`, front matter and expressions that was taken
  for styles; selectors after pseudo-elements; pairs of properties that set each other; rules and values that only some
  browsers take, in `check` and `explain`; uses of names that `rename` changed or listed too few of; and correct newer
  CSS, CSS Modules and Tailwind themes that were reported. The cases are in `scope.test.mjs`, `selectors.test.mjs`,
  `effects.test.mjs` and the tests of each crate.
- **Remaining:** A review of security was started and did not finish, so there is none.

## Checks

| Check | Result |
| --- | --- |
| `cargo test --workspace` | 282 passed |
| `cargo fmt`, `cargo clippy` with warnings as errors | clean |
| `cargo check --workspace --all-targets` with Rust 1.88 | passes |
| `npm test` in `tests/browser` | 246 passed |
| `validity`, `selectors` and `effects` tests with four more seeds, twelve others with two or three | passed |
| Fuzz test with 4,000 inputs and another seed | passed |
| `npm test` in `editors/vscode` | passed |
| `tools/build-playground.mjs` | builds; its tests pass |

Not run: Linux and macOS, because CI has not seen these changes; and a check for known vulnerabilities.
