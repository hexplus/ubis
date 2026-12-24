# Tracker

What is done, what is not, and how it was checked. Why in this order: [plan](IMPLEMENTATION_PLAN.md). What was wrong:
[gaps](GAP_ANALYSIS.md). Where it started: [baseline](BASELINE.md).

A state is one of NOT_STARTED, IN_PROGRESS, IMPLEMENTED, VERIFIED, BLOCKED and DEFERRED. VERIFIED means that the
acceptance criteria were checked, and the evidence says how. Evidence is from 24 December 2026, on the machine of the
baseline.

| Task | Priority | What | Depends on | State |
| --- | --- | --- | --- | --- |
| [C1](#c1-slots-follow-the-nearest-recipe) | P0 | Slots follow the nearest recipe | | VERIFIED |
| [C2](#c2-css-that-browsers-do-not-know) | P0 | CSS that browsers do not know is reported | | VERIFIED |
| [C3](#c3-explain-and-invalid-declarations) | P0 | `explain` and invalid declarations | C2 | VERIFIED |
| [C4](#c4-imports) | P1 | Imports in `analyze` and `externalCss` | | VERIFIED |
| [C5](#c5-findings-can-be-suppressed) | P1 | Findings can be suppressed | | VERIFIED |
| [S1](#s1-class-expressions-in-check) | P1 | Class expressions in `check` | | NOT_STARTED |
| [S2](#s2-a-graph-of-what-uses-what) | P2 | A graph of what uses what | | NOT_STARTED |
| [S3](#s3-unused-tokens-and-keyframes) | P2 | Unused tokens and keyframes | S1, S2 | NOT_STARTED |
| [F1](#f1-a-cache-between-runs) | P2 | A cache between runs | S2 | NOT_STARTED |
| [D1](#d1-editors) | P2 | References, renaming, semantic highlighting | S2 | NOT_STARTED |
| [D2](#d2-impact-of-a-change) | P2 | Impact of a change | S2 | NOT_STARTED |
| [E1](#e1-sarif) | P1 | SARIF | | VERIFIED |
| [E2](#e2-other-build-tools) | P2 | Build tools other than Vite | | NOT_STARTED |
| [E3](#e3-a-first-release) | P1 | A first release | | BLOCKED |
| [E4](#e4-mcp-server) | P3 | MCP server | D2 | NOT_STARTED |
| [V1](#v1-comparison-and-corpus) | P2 | Comparison and corpus | | NOT_STARTED |
| [V2](#v2-independent-review) | P1 | Independent review of everything above | all | NOT_STARTED |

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
- **Source:** `crates/analysis/src/validity.rs`, `validity_data.rs`, `tools/gen-validity.mjs`
- **Tests:** `tests/browser/validity.test.mjs`; the tests in `validity.rs`; `misspelled_css_is_a_warning_and_still_compiles`
- **Evidence:** About 72,000 declarations in each run, with several seeds. None of those accepted was reported. The same for
  the values in 902 published files.
- **Remaining:** About 41% of the random declarations that all browsers drop are reported; the rest is not noticed. The table
  has to be generated again for new browsers. See [ADR 9](../adr/0009-validity-from-browsers.md).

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

- **Description:** Judge classes that scripts put together, with the code that `prune` uses.
- **Accepted when:** no certain finding for a class that a script can make, on random scripts and projects.
- **Source:** `crates/compiler/src/values/`, `crates/compiler/src/check.rs`
- **Tests, evidence:** none yet. `values.test.mjs` and `components.test.mjs` have to be extended.
- **Remaining:** everything.

## S2: A graph of what uses what

- **Description:** Recipes, variants, slots, tokens, files and markup, and what connects them.
- **Accepted when:** it is built from the maps that exist, and its size grows with the input and not its square.
- **Source:** `crates/compiler/src/model.rs`, `names.rs`, `crates/analysis/src/ir.rs`
- **Tests, evidence:** none yet.
- **Remaining:** everything.

## S3: Unused tokens and keyframes

- **Description:** Report them; leave them out with `prune` only if no script can use them.
- **Accepted when:** random projects look the same with and without `prune`.
- **Source:** `crates/compiler/src/`
- **Tests, evidence:** none yet.
- **Remaining:** everything.

## F1: A cache between runs

- **Description:** Do not repeat work for files that did not change.
- **Accepted when:** output is identical with and without it after random edits, and it is measurably faster.
- **Source:** `crates/project/src/lib.rs`
- **Tests, evidence:** none yet.
- **Remaining:** everything. It may not be worth it: 4,000 recipes take under a second.

## D1: Editors

- **Description:** References, renaming, semantic highlighting and symbols of the workspace.
- **Accepted when:** renaming changes each certain use, and says which uses it cannot be certain of.
- **Source:** `crates/lsp`, `editors/vscode`
- **Tests, evidence:** none yet.
- **Remaining:** everything.

## D2: Impact of a change

- **Description:** Commands that say what a recipe, token or file affects.
- **Accepted when:** answers name what is unknown.
- **Source:** `crates/cli/src/main.rs`
- **Tests, evidence:** none yet.
- **Remaining:** everything.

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
- **Source:** `packages/`, `examples/`
- **Tests, evidence:** none yet.
- **Remaining:** everything.

## E3: A first release

- **Description:** Publish the packages and the extension.
- **Accepted when:** a new project can install Ubis by following the README.
- **Source:** `packages/`, `tools/`, [releasing](../releasing.md)
- **Tests, evidence:** none yet.
- **Remaining:** Blocked by decisions of the owner: names, accounts and permission to publish.

## E4: MCP server

- **Description:** `explain`, `check` and D2 as tools for agents.
- **Accepted when:** it gives the same answers as the command line and reads only the project.
- **Source:** none yet.
- **Tests, evidence:** none yet.
- **Remaining:** everything.

## V1: Comparison and corpus

- **Description:** The same projects with other tools, and stylesheets in which people have marked the real problems.
- **Accepted when:** anyone can run the comparison again, and it shows where Ubis is worse.
- **Source:** none yet.
- **Tests, evidence:** none yet.
- **Remaining:** everything.

## V2: Independent review

- **Description:** Review the finished work again without trusting it, and try it on a real project.
- **Accepted when:** what it finds is fixed or listed as a limit.
- **Source:** all.
- **Tests, evidence:** none yet.
- **Remaining:** everything.

## Checks after C1 to C4

| Check | Result |
| --- | --- |
| `cargo test --workspace` | 194 passed |
| `cargo fmt`, `cargo clippy` with warnings as errors | clean |
| `cargo check --workspace --all-targets` with Rust 1.88 | passes |
| `npm test` in `tests/browser` | 165 passed |
| `explain`, `states`, `values` and `components` tests with one more seed (11) | passed |
| `npm test` in `editors/vscode` | passed |
| `tools/build-playground.mjs` | builds; its 25 tests pass |

Not run: Linux and macOS, because CI has not seen these changes; and a check for known vulnerabilities.
