# Compatibility

What automated tests confirm. An empty cell means that it was **not tested**, not that it fails.

## How CSS is written

What Ubis can do with each, and what a test confirms. All tests run against the published tools.

| | Mistakes in the CSS | Classes without effect | Places in the source | Correct, rename |
| --- | --- | --- | --- | --- |
| CSS files; `<style>` and `style` in HTML, Vue, Svelte, Astro | Yes | Yes | Yes | Yes |
| Tailwind 3 and 4 | In the CSS that is built | Yes, with that CSS | Yes, version 4 with a source map | Not utilities |
| Bootstrap 5 | Yes | Yes | It is CSS | |
| CSS Modules | Yes, and [missing names](../diagnostics.md#css-modules-ub5002) in scripts. Not `styles[name]`, destructuring or `$style` | No | Yes | Yes |
| Sass, Less | In the CSS that is built | With that CSS | Yes, with a source map | The source has to be changed by hand |
| PostCSS, Lightning CSS | In the CSS that is built | With that CSS | Yes, with a source map. Of Lightning CSS often only the rule | The source has to be changed by hand |
| UnoCSS, Panda, vanilla-extract, StyleX, Emotion, styled-components | Not tested. Styles in scripts are not read; CSS that a build writes can be named | | | |

"Yes" for CSS that a tool writes does not mean that Ubis understands the language of that tool.

## Frameworks

These examples use [recipes](../language.md), and test that the result works in the framework.

Versions are those in `examples/`, on 24 December 2026. Each runs in Chromium, Firefox and WebKit.

| | Production build | Dev server, hot updates | Server or static rendering | Hydration |
| --- | --- | --- | --- | --- |
| HTML, JavaScript | Yes | | | |
| React 19.3, Vite 8.4, TypeScript 7.1 | Yes | Yes | | |
| Next.js 16.5, App Router | Yes | | Yes | Yes |
| Vue 3.5 | Yes | Yes | | |
| Svelte 5.63 | Yes | Yes | | |
| SolidJS 1.9 | Yes | Yes | | |
| SibuJS 5.3 | Yes | Yes | | |
| Astro 7.5 | Yes | | Static | |
| Angular 22.3, TypeScript 6.0 | Yes | | | |
| Nuxt, SvelteKit, SolidStart, SolidJS 2, Lit, Web Components | | | | |

## Build tools

| | |
| --- | --- |
| Vite 8.4 | Plugin, tested |
| Next.js, Angular and Astro with their own tools | They load the compiled file, tested |
| webpack 5.114, Rspack 2.3, esbuild 0.28, PostCSS 8.5 with cssnano 10 | Production build of the compiled file, minified, tested |
| Turbopack | Tested as part of Next.js |
| Rollup by itself | It has no CSS of its own. Not tested |
| Parcel 2.16 | Not tested: with the dependencies of 24 December 2026 it stops before it reads a file |

## What the output needs

| Feature in the output | When | Browsers |
| --- | --- | --- |
| `:where()`, `:is()` | Always | Chrome 88, Safari 14, Firefox 78 |
| `@layer` | With `layer` | Chrome 99, Safari 15.4, Firefox 97 |
| Style queries, `@container style()` | Variants with slots, where recipes of one kind alternate four times or more. Skipped by older browsers | Chrome 111, Safari 18, Firefox 151 |

The versions are from documentation. Tests only run in the current browsers.

## Systems

CI tests Linux and Windows on every push. The macOS job of the last run was cancelled before it finished.
