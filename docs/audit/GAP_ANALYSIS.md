# Gaps

The first part compares the repository with what Ubis is meant to be: a tool for any CSS, with recipes as an option. The
second lists what was missing or wrong at the [baseline](BASELINE.md).

## For any CSS

**Used as it is.** The kernel (`crates/cascade`), the parser, the model of stylesheets with imports and layers (`ir.rs`),
validation, `analyze`, `explain`, diagnostics with places, ignoring, SARIF, and the optimizer with its verifier never
knew about recipes. Reading classes in markup and scripts did not either, and is a crate of its own now.

**Made more general.** `check` asked for recipes, and now reads any project. The language server still answers only for
`.ubis.css` and the markup that uses it. `explain` needs the stylesheets named, also when the page links them.

**Changes in structure.** Corrections: findings have a text that says what to do, but no edit that a program can apply.
Source maps: no part reads them, so a finding in generated CSS names the generated file. Both can be added beside
what exists. Nothing has to be rewritten.

**Moved down.** A graph of recipes, unused tokens, and more syntax.

**Moved up.** Corrections, comparison with an earlier state in CI, ordinary CSS in editors.

**Left for later.** Inspecting a running browser, refactorings beyond renaming, MCP.

**Missing entirely.** `fix`, baselines, source maps as input, resolving custom properties and inheritance in `explain`,
targets for browser compatibility.

**Risks of the change**: false findings in projects that never chose Ubis' rules; a correction that changes a page;
promises about tools that nobody tested. See [risks](RISK_REGISTER.md).

## At the baseline

By importance:
**P0** correctness, security or meaning; **P1** production readiness, or a large problem for users; **P2** a clear
improvement; **P3** optional. Work on them is in the [tracker](IMPLEMENTATION_TRACKER.md).

### Found and confirmed

| Gap | Class | How it was confirmed | Task |
| --- | --- | --- | --- |
| A slot in nested recipes could follow the wrong one, from four alternating levels on | P0 | Random trees up to nine levels deep: 465 wrong slots in each browser | C1 |
| Misspelled properties, invalid values, units and selectors were not reported | P0 | `colr: red` passed `check` and `analyze` | C2 |
| `explain` named a declaration as the winner that browsers skip | P0 | `display: banana` "wins". Not in the list of known limits | C3 |
| `analyze` and `externalCss` did not follow `@import`, but `explain` did | P1 | Documented, and seen in the code | C4 |
| An `@import` that browsers ignore was only counted, not reported | P1 | It was in `notModeled` of the JSON output | C4 |
| `check` does not judge class strings with dynamic parts | P1 | `crates/markup/src/values/` can follow such expressions, but only `prune` used it | S1 |
| Findings cannot be suppressed, and their severity cannot be set | P1 | No such setting. More urgent now that there are more warnings | C5 |
| No SARIF | P1 | `--format` has `human` and `json` | E1 |
| Nothing is published | P1 | [Releasing](../releasing.md) lists what has to be decided | E3 |
| Nothing is cached between runs | P2 | [Measurements](../benchmarks.md) | F1 |
| No references, renaming, semantic highlighting or symbols of the workspace in editors | P2 | The requests that `crates/lsp` answers | D1 |
| No graph, no analysis of impact | P2 | No such command | S2, D2 |
| Unused tokens and keyframes are kept and not reported | P2 | [Status](../status.md) | S3 |
| No comparison with other tools, no corpus of marked findings | P2 | [Measurements](../benchmarks.md#not-measured) | V1 |
| No MCP server | P3 | | E4 |

### Checked and in order

- The documents matched what the program did, wherever they were compared, except for C3.
- Recipes that compose each other, contradictory orders, two values of one axis, competing properties and duplicate
  definitions are all reported, with places. Circular imports end.
- Panics, deep nesting and broken input are covered by `crates/cli/tests/fuzz.rs`, unbounded work by limits in the code.
- Every rewrite of the optimizer has a written argument and is verified by separate code.
- The structure needs no rewrite. What several commands need is already shared.

### Not looked into yet

Frameworks beyond the [matrix](COMPATIBILITY_MATRIX.md), other build tools than Vite, memory, projects with more
than 4,000 recipes, and Shadow DOM.
