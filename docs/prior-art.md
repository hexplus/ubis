# Prior art

What other projects do, and what Ubis adds. Studied in December 2026 from source code, documentation and
papers; versions are the ones on npm at the time. Nothing here was measured; see
[measurements](benchmarks.md#not-measured).

## Capabilities

| Project | License | Relevant capability | Limit that matters here |
| --- | --- | --- | --- |
| [Tailwind CSS](https://tailwindcss.com/docs/detecting-classes-in-source-files) 4.3, [UnoCSS](https://unocss.dev/guide/extracting.html) 66 | MIT | Utilities generated from classes found in source files | Conflicts between utilities are left to the author or to a merge library |
| [Stylable](https://stylable.io/docs/guides/handbook/intro) 6.1 | MIT | CSS superset with component APIs, typed states, and over 100 diagnostics | Diagnostics concern names and structure; closest precedent for the language |
| [Panda CSS](https://panda-css.com/docs) 2.8 | MIT | Tokens, recipes, typed variants, static extraction | Styles must be statically analyzable in JS or TS source |
| [vanilla-extract recipes](https://vanilla-extract.style/documentation/packages/recipes/) 0.5 | MIT | Typed variants with defaults and compound variants | A runtime function (`createRuntimeFn`) joins the class names |
| [StyleX](https://engineering.fb.com/2025/11/11/web/stylex-a-styling-library-for-css-at-scale/) | MIT | Avoids conflicts by restricting authoring to resolvable patterns | Requires adopting its authoring model |
| [tailwind-merge](https://github.com/dcastil/tailwind-merge) 3.7 | MIT | Resolves conflicts using a table of class groups | Knows class names, not declarations; runs in the client |
| [Stylelint](https://stylelint.io/user-guide/rules/no-descending-specificity/) 18.3 | MIT | Specificity and duplicate rules | `no-descending-specificity` documents that it ignores the DOM, `!important` and individual properties |
| [Lightning CSS](https://lightningcss.dev/) 1.33 | MPL-2.0 | Parsing, lowering, minification; merges adjacent rules with equal selectors or equal declarations | No explanation of rewrites; does not look past neighbours |
| [CSSO](https://github.com/css/csso) 5.0 | MIT | Merges rules across others when a selector comparison says it is safe | No explanation; usage data must be supplied by hand |
| [PurgeCSS](https://www.purgecss.com/configuration) 9.1 | MIT | Removes selectors whose names are not found in content | Dynamic names need a safelist |

## Research

- Hague, Lin and Hong, [CSS Minification via Constraint
  Solving](https://anthonywlin.github.io/papers/toplas19.pdf). Formalizes CSS3
  selectors, reduces selector intersection to integer arithmetic, and uses Max-SAT to
  find rule merges that preserve semantics. Media queries are left as future work.
- Hague, Lin and Ong, [Detecting Redundant CSS Rules in HTML5
  Applications](https://anthonywlin.github.io/papers/css-html5.pdf). Proves rules
  unreachable for an abstraction of applications that modify the DOM.

Our selector intersection is much weaker than the first paper's: no sibling
combinators and no `:nth-child()`. It answers "unknown" there.

## What is not new

Recipes, typed variants, tokens, static CSS output, specificity warnings, conflict
resolution and semantics-preserving minification all exist, several of them in
better form than here.

## What might be worth having

No project above was found to offer this combination:

1. **Conflicts reported between composed components**, on real declarations, with a
   concrete element that shows the conflict and a way to record the decision.
2. **`explain` from the source**, for an element or a state that nobody has rendered yet.
3. **Three-valued answers.** "Unknown" is reported as unknown.
4. **Rewrites checked by separate code** that does not trust the optimizer.
5. **Useful without adoption:** 2, 3 and 4 work on any CSS file.

Whether that helps people is unproven. Two things could show that it does not:
developers finding UB2102 warnings to be noise, or teams with typed utilities not
having the problem. Neither has been tested.

## Name

The project is called Ubis. `ubis` was unclaimed on npm on 23 December 2026.
