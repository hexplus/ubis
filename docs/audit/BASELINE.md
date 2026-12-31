# Baseline

The state of commit `04e512f` on 24 December 2026, before the work in the [tracker](IMPLEMENTATION_TRACKER.md) began.
Machine: Windows 11, Intel i7-12650H, Rust 1.99, Node 26.15. Browsers: Chromium 161, Firefox 162, WebKit 27.2.

## Tests

| Suite | Result |
| --- | --- |
| `cargo test --workspace` | 180 passed |
| `npm test` in `tests/browser` | 162 passed, 108 s |
| CI for this commit | Linux and Windows passed, macOS was cancelled, and so the run counts as failed |
| Extension, `npm test` in `editors/vscode` | Not run here; passed in CI |

## Speed

Median of five runs, including the start of the program. The project with 1,000 recipes is generated: two axes, five
variants and a slot each, ten recipes in a file.

| Input | Command | Time |
| --- | --- | --- |
| 1,000 recipes | `check --markup` | 0.17 to 0.32 s |
| 1,000 recipes | `compile`, 553 kB of CSS | 0.17 to 0.33 s |
| Bootstrap 5.3.9 | `analyze` | 0.49 to 0.51 s |
| Bulma 1.0.4 | `analyze` | 0.92 to 0.97 s |

The ranges are from separate measurements on the same machine, which was also doing other things. Differences smaller than
that mean nothing. Memory was not measured. [Measurements](../benchmarks.md) has more.

## Structure

Nine crates; the arrows of dependency go from `cli` and `lsp` through `project`, `compiler` and `analysis` to `syntax` and
`cascade`, without circles. `cascade` has no dependencies. Unsafe code is forbidden in the whole workspace.

Direct dependencies of the program: `cssparser` (MPL-2.0), `clap` and `serde_json` (MIT or Apache-2.0). No tool for
known vulnerabilities was run, because none is installed; see [the risks](RISK_REGISTER.md).

There were no issues on GitHub.
