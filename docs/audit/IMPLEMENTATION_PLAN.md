# Plan

The order of work, and why. States are in the [tracker](IMPLEMENTATION_TRACKER.md); what is missing and what can be
used again is in the [gaps](GAP_ANALYSIS.md).

Ubis is a tool for any CSS: it finds, corrects, explains and prevents problems in projects as they are. Recipes stay,
as an option. So work on any CSS comes first, and the language grows only when somebody needs it.

1. **Check any project** (U1 to U3). Without configuration. Validation goes on from declarations to conditions,
   keyframes and at-rules. Few findings, and right ones, are worth more than many.
2. **Correct** (X1). A correction has a class: what is proven to change nothing, and what brings back an intention.
   Only the first is applied without being asked for. Each is checked again before a file is written.
3. **Explain any page** (P1). The engine works on any CSS. It should need fewer options.
4. **Where CSS comes from** (T1 to T3). Tailwind, Bootstrap, CSS Modules and Sass through the CSS they produce, with
   source maps back to what people wrote.
5. **Where people work** (D1, I1). Editors for ordinary CSS. In CI, only what a change made worse fails.
6. **Proof** (V1, V2), then a release (E3), which needs decisions of the owner.
7. **Later** (S2, D2, E4): what a change affects, other refactorings, MCP.

## Targets

- No finding for CSS that a tested browser accepts, on random and on published stylesheets.
- No class reported as without effect that a browser shows an effect of, on random pages.
- `ubis check .` on a project with a few hundred files in under 2 s, on the machine of the baseline.
- 1,000 recipes: `check` with markup under 0.5 s. `analyze` on Bootstrap under 1 s.

## Decided

- **Findings that can be silenced came early.** A check that cannot be silenced gets switched off as a whole.
- **Unknown properties are warnings and not errors.** The list of what browsers know ages, and an error would break
  builds for CSS that is newer than Ubis. `--strict` makes them fail.
- **Tailwind is not modelled.** Ubis reads the CSS that Tailwind writes. A list of its utilities would be wrong with the
  next version or the first plugin.
- **Classes that no stylesheet has are not reported.** Scripts, tests and other packages use such classes everywhere.
