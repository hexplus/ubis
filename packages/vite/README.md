# vite-plugin-ubis

Runs the `ubis` compiler from Vite 7 or later. Not published yet; the examples use it through a
`file:` dependency.

```js
import ubis from "vite-plugin-ubis";
export default { plugins: [ubis({ binary: "../target/release/ubis" })] };
```

```json
{ "input": ["styles"], "outDir": "src/generated", "markup": ["src"], "externalCss": [] }
```

With `"split": true`, routes can import `./generated/recipes/button.js` and so on; Vite then loads their
styles with them. See [separate files](../../docs/language.md#separate-files).

Import the output once, as with any stylesheet: `import "./generated/ubis.css"`.

| | Dev server | Build |
| --- | --- | --- |
| Error in a recipe | Overlay; the last good styles stay | Fails |
| Error in `markup` | Printed | Fails |
| Warning | Printed | Printed; fails with `"strict": true` |

With `"strict": true`, a warning in a recipe counts as an error in the dev server too.

## Options

| Option | Meaning |
| --- | --- |
| `cwd` | Directory of `ubis.config.json`; Vite's root by default |
| `binary` | The compiler, as a command or a path relative to `cwd`. By default the one from `ubis-cli` if the project has it, otherwise the command `ubis`. `UBIS_BIN` overrides it |

## Limits

- The compiler has to be there: from the package [ubis-cli](../cli/README.md), on the `PATH`, or
  through `binary`.
- Vite does not watch directories named `node_modules`, `.git` or `test-results`.
- Tested with Vite 8 and React, Vue, Svelte, SolidJS and SibuJS. Not tested with Astro,
  SvelteKit or Nuxt, which also use Vite.
