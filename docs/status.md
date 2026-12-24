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
| Checking class strings in markup | Yes; static strings only |
| Conflict analysis between composed recipes | Yes |
| `init`, `check`, `compile`, `watch`, `analyze`, `optimize` | Yes |
| `explain`, for recipes, any CSS, and elements of an HTML file | Yes; compared with browsers on random pages |
| Rewrites OPT001 to OPT003 with verification | Yes |
| Vite plugin: hot updates, overlay, build errors, `vite build --watch` | Yes; not published |
| Language server, `ubis lsp`, and a VS Code extension | Yes; not published. See [editors](editors.md) |
| [Playground](https://hexplus.github.io/ubis/) in the browser | Yes, in the three browsers. One stylesheet and one page; no `prune`, `split` or imports |
| npm packages with prebuilt programs | The packing works; not published. See [releasing](releasing.md) |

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

[release.yml](../.github/workflows/release.yml) **has never run**; what was tried by hand is in
[releasing](releasing.md).

## Known limits

- When recipes of one kind are nested and their variant switches more than twice, a slot can follow
  the wrong one; see [slots](language.md#slots).
- `analyze` does not follow `@import`; `explain` follows it to local files.
- `explain` cannot always name a winner, and then says what is open; see its [limits](explain.md#limits).
  `--html` needs HTML with nothing for a browser to repair.
- Misspelled properties, invalid values and unknown pseudo-classes, such as `colr: red`, are not reported.
- The markup checker does not evaluate expressions; see [diagnostics](diagnostics.md).
- Global CSS from elsewhere that targets a modifier's name, such as `.danger`, still applies.
- Leaving out variants does little for applications whose variants arrive as data; see
  [ADR 6](adr/0006-pruning.md).
- With `split`, elements that combine classes from two files are only checked in static markup.
- SARIF and graph output do not exist. The only automatic fix is for misspelled names, in editors.
- Editors other than VS Code have not been tried. Renaming and finding references are not supported.
- Nothing is cached between runs; see [measurements](benchmarks.md).
- Tokens that nothing uses are kept.
- Diagnostics have not been evaluated on a labeled corpus.
- Nothing is published: no npm packages, no extension, no release.

## Next

1. Development servers and server rendering beyond Vite: Next.js, then Nuxt and SvelteKit.
2. A first release, for which [releasing](releasing.md) lists what has to be decided.
