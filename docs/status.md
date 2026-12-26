# Status

## Implemented and tested

| Area | State |
| --- | --- |
| Parsing CSS and the extension | Yes |
| Token types; importing `.ubis.css` files | Yes |
| Leaving out unused recipes and variants; separate files | Yes; tried on random projects, not on a real one |
| Tokens, themes, recipes, axes, compound variants, slots and their variants, composition | Yes |
| Native CSS, source map, manifest, TypeScript declarations | Yes |
| Variants as classes, namespace, legacy attributes | Yes |
| Properties, values, units, selectors, conditions and at-rules that no browser accepts | Yes; compared with browsers on random ones, and tried on published stylesheets. Of mistakes made in published CSS, over 99% are [found](evaluation.md) |
| What one of the [browsers of a project](diagnostics.md#browsers-of-a-project-ub0015) does not have | Yes; compared with the three on random declarations and selectors |
| Checking any [project](checking.md) without configuration | Yes; tried on ten public ones. Classes without effect are compared with browsers on random pages |
| Useless classes of Tailwind 3 and 4 and Bootstrap 5 | Yes; compared with browsers on random elements, with the published packages |
| Names of [CSS Modules](diagnostics.md#css-modules-ub5002) in scripts and in `composes` | Yes; compared with postcss-modules on random files. Classes that no script uses are not reported |
| Checking classes in markup | Yes, with conditions; variables are not followed |
| [Correcting](corrections.md) what is found | Yes; what is called safe is compared with browsers on random pages |
| Naming the source of generated CSS, through [source maps](checking.md#what-is-read) | Yes; compared with the real Sass, Less, PostCSS, Lightning CSS and Tailwind on random files |
| Ignoring findings, severity for a project, directories without findings, SARIF | Yes |
| Only [new findings](checking.md#only-what-is-new), compared with a file or a commit | Yes; tried on one public project |
| Conflict analysis between composed recipes | Yes |
| `init`, `check`, `fix`, `doctor`, `compile`, `watch`, `analyze`, `optimize` | Yes |
| `explain`, for recipes, any CSS, and elements of an HTML file with its own stylesheets | Yes; the winner and the value are compared with browsers on random pages |
| Rewrites OPT001 to OPT003 with verification | Yes |
| [`verify`](verifying.md): is a changed stylesheet the same for every element? | Yes; compared with browsers on random stylesheets and changes |
| [`impact`](impact.md): what depends on a name, a rule, a file or a change | Yes, except for recipes; compared with browsers on random pages |
| Vite plugin: hot updates, overlay, build errors, `vite build --watch` | Yes |
| Language server, `ubis lsp`, and a VS Code extension | Yes; the extension is not published. See [editors](editors.md) |
| [`mcp`](agents.md): tools for AI agents | Yes; tried with the official TypeScript SDK, not with a particular agent |
| [Playground](https://hexplus.github.io/ubis/) in the browser | Yes, in the three browsers. One stylesheet and one page; no `prune`, `split` or imports |
| npm packages with prebuilt programs | Yes, version 0.1.0; used on Windows, macOS and Linux, and installed from npm on Windows. See [releasing](releasing.md) |

## Framework support

| Target | State |
| --- | --- |
| Plain HTML | Variants, states, themes, composition, third-party CSS |
| React 19, Vite 8 | Production build: reactive changes, typed helper. Dev server: hot updates that keep state |
| Next.js 16, App Router | Production build: server markup without scripts, hydration, client navigation |
| Vue 3.5, Svelte 5, SolidJS 1.9, SibuJS 5 (Vite 8) | Production build in the client: reactive changes. Dev server: as for React |
| Astro 7 | Static build, changes from a script |
| Angular 22 | Production build with zoneless change detection |
| SolidJS 2, Nuxt, SvelteKit | **Untested.** The Vite plugin for Solid does not support version 2 yet |

Each tested row runs in Chromium, Firefox and WebKit. Not tested: development
servers without the Vite plugin, and server rendering in frameworks other than Next.js and Astro.

## Continuous integration

[ci.yml](../.github/workflows/ci.yml) runs on pushes to `main`, on pull requests and by hand:
formatting, lints and a check with Rust 1.88 first, then every test on Linux (Node 22), macOS and
Windows (Node 26). The VS Code extension is tested on Linux only.

[pages.yml](../.github/workflows/pages.yml) publishes the playground when CI has passed on `main`.

[release.yml](../.github/workflows/release.yml) compiles and packs a release and tries its packages on Windows, macOS and
Linux; see [releasing](releasing.md).

## Known limits

- Where recipes of one kind alternate between variants four times or more around a slot, browsers without style
  queries show the slot without its variant; see [slots](language.md#slots).
- `explain` cannot always name a winner, and then says what is open; see its [limits](explain.md#limits).
  `--html` needs HTML with nothing for a browser to repair.
- Some wrong values are not noticed; see [diagnostics](diagnostics.md#names-and-values-ub0004-to-ub0008).
- What browsers accept is recorded for one version of each. The generators in `tools/` have to be run for newer ones.
- The markup checker follows no variables; see [diagnostics](diagnostics.md#markup-ub4001-to-ub4007).
- Global CSS from elsewhere that targets a modifier's name, such as `.danger`, still applies.
- Leaving out variants does little for applications whose variants arrive as data; see
  [ADR 6](adr/0006-pruning.md).
- With `split`, elements that combine classes from two files are only checked in static markup.
- Graph output does not exist.
- Editors other than VS Code have not been tried. Recipes cannot be renamed.
- Nothing is cached between runs; 20,000 files take about 4 seconds. See [measurements](benchmarks.md).
- Tokens that nothing uses are kept.
- Ubis reports what no browser accepts and, for [browsers that you name](diagnostics.md#browsers-of-a-project-ub0015),
  what one of them does not have. It knows one version of each. What an older one lacks, it does not say.
- Classes of CSS Modules are not checked for having no effect, nor for being unused.
- What browsers discard has been [evaluated](evaluation.md) on published CSS. Which of the other findings people want is not
  known.
- The VS Code extension is not on the Marketplace.

## Next

1. Development servers and server rendering beyond Vite: Next.js, then Nuxt and SvelteKit.
2. The VS Code extension on the Marketplace, which needs a [publisher](releasing.md#the-vs-code-extension).
