<h1 align="center">
  UBIS<br>
  <sub>The semantic analysis engine for CSS.</sub><br><br>
</h1>

## Make CSS predictable

Ubis finds, explains, corrects and prevents problems in CSS.
Any CSS. Any framework. Any project.

**▶ [Open the playground](https://hexplus.github.io/ubis/)**: paste CSS and HTML, click an element, and see which
declaration wins and why. It runs in your browser: nothing to install, and what you type is not sent anywhere.

You keep your framework, your styling tools and your files as they are. Ubis is a command-line program written in Rust,
with a language server for editors and [tools for AI agents](#useful-for-ai-agents). It reads the
source and runs none of your code.

**Status: early.** Version 0.1.0 is the first release. What is described here works and is tested; see
[what is ready](#what-is-ready).

## In a project that you have

No configuration, no migration. Shortened:

```text
$ ubis check
warning[UB5001] (possible): `btn-danger` does nothing here: `btn-quiet` sets the same and wins
  --> index.html:6:24  <button class="btn btn-danger btn-quiet" id="delete">Delete</button>
  --> src/app.css:6:14  .btn-quiet { background: transparent; }  (this wins)
  --> src/app.css:5:15  .btn-danger { background: crimson; }  (over this)
  note: it comes later in the stylesheet; the order of classes in markup does not decide
  help: remove `btn-danger`, or `btn-quiet` if that is the one you did not mean

warning[UB0005] (possible): no tested browser accepts `8` for `padding`
  --> src/app.css:2:12  padding: 8 16px;
  note: browsers skip this declaration
  help: a length needs a unit: `8px`

warning[UB0011]: no tested browser accepts `768` for `min-width`
  --> src/app.css:14:20  @media (min-width: 768) {
  note: this part is never true, and neither is its opposite
  help: a length needs a unit: `768px`
```

What browsers accept was asked of Chromium, Firefox and WebKit. Of mistakes made in published stylesheets, Ubis finds
[over 99%](docs/evaluation.md), and it reported nothing there that a browser accepts. "(possible)" means that something
Ubis cannot see could change the answer; see [what the answers mean](docs/confidence.md).

### Correct it

`ubis fix` changes a file by itself only where it is proven that browsers show the same. What was probably
meant is a suggestion, and waits for you:

```text
$ ubis fix --suggested --dry-run
--- a/src/app.css
+++ b/src/app.css
@@ -1,5 +1,5 @@
 .btn {
-  padding: 8 16px;
+  padding: 8px 16px;
   background: var(--accent, teal);
 }
```

### Understand it

Why is this button not red?

```text
$ ubis explain --html index.html --select "#delete" --property background-color
wins                  background: transparent
    .btn-quiet  (0,1,0)
    src/app.css:6
overridden            background: crimson
    .btn-danger  (0,1,0)
    src/app.css:5
    ranks below the one above by source order
```

### Change it without surprises

`ubis impact .btn` lists the rules and the elements that depend on a class.
`ubis verify --since main` proves that a changed stylesheet gives every element the same styles, or says what is
different. In CI, `ubis check --strict --since origin/main` fails only for [new mistakes](docs/checking.md#only-what-is-new).

## Useful for AI agents

An AI agent changes CSS without seeing the page, so it has to guess what a class does and what a change breaks. Ubis
answers that from the source, and the same files always give the same answer:

| When an agent | It can ask |
| --- | --- |
| is about to change a class | `ubis impact .btn`: which rules and elements depend on it |
| does not know why a style is not applied | `ubis explain`: which declaration wins, and why |
| has made a change | `ubis check --since HEAD`: which mistakes are new |
| must keep the page as it was | `ubis verify --since HEAD`: whether it is proven that every element gets the same styles, and if not, what changed |

Where something cannot be decided, the answer says so, and the agent knows where to look. No AI service is involved.

Agents that run commands can read [llms.txt](llms.txt), and add `--format json` to these commands. For agents that use
the Model Context Protocol, `ubis mcp` offers the same answers as tools, none of which writes to your files:

```json
{ "mcpServers": { "ubis": { "command": "ubis", "args": ["mcp"] } } }
```

It was tried with the client of the official TypeScript SDK, and not with a particular agent.
See [docs/agents.md](docs/agents.md).

## Get started

To try it in a project, without installing anything there:

```sh
npx ubis-cli check
```

To keep it, with Node 22 or later:

```sh
npm install --save-dev ubis-cli
npx ubis check        # what is wrong
npx ubis doctor       # what Ubis can read here, and what would help
```

After `npm install --global ubis-cli`, the command is `ubis` everywhere, as in this document. The package has programs for
Windows, macOS and Linux. With Rust 1.88 or later you can also build it, in a copy of this repository:
`cargo install --path crates/cli`.

Two settings in `ubis.config.json` are useful in many projects. Both are optional:

```json
{ "browsers": ["chromium", "firefox", "webkit"], "exclude": ["legacy"] }
```

With `browsers`, Ubis also reports [what one of them does not have](docs/diagnostics.md#browsers-of-a-project-ub0015). It
knows one version of each, and no older ones. In what `exclude` lists, [nothing is
reported](docs/checking.md#leaving-out-directories). [All settings](docs/language.md#configuration)

| Command | What it does |
| --- | --- |
| `ubis check` | Checks any [project](docs/checking.md): its CSS, and the classes in its markup. Writes nothing |
| `ubis fix` | [Corrects](docs/corrections.md) what is found, where it is proven that browsers show the same, and lists what else could be corrected |
| `ubis explain` | Says which declaration wins for a property, and why |
| `ubis impact` | Shows [what depends](docs/impact.md) on a class, a custom property, a rule or a file, or on what a branch changed |
| `ubis verify` | [Proves](docs/verifying.md) that a changed stylesheet gives every element the same styles, or says what is in the way |
| `ubis rename` | [Renames](docs/renaming.md) a class, an ID, a custom property or an animation in all files, and lists the places that need a look |
| `ubis doctor` | Says what of a project can be read, what cannot, and what would help |
| `ubis analyze` | Reports on any CSS file, whatever produced it. Never changes it |
| `ubis optimize` | Rewrites any CSS file where a separate verifier confirms that nothing changes |
| `ubis lsp` | Language server for editors |
| `ubis mcp` | The questions above as tools for [AI agents](docs/agents.md). Writes nothing |
| `ubis compile`, `ubis watch` | For [recipes](#recipes-if-you-want-them): writes the CSS, a source map, a manifest and a typed helper, once or on every change |

## With your tools

| You write | What Ubis does |
| --- | --- |
| CSS, also in HTML, Vue, Svelte and Astro | Reads it, and the classes in markup, JSX and scripts |
| Tailwind, Bootstrap | Judges the classes by the CSS that comes out: `ubis check . dist/app.css` |
| Sass, Less, PostCSS | Reads the CSS that comes out. With a source map, findings name the file you wrote |
| CSS Modules | Knows which names a module has, and reports `styles.titel` |
| Styles in scripts, such as styled-components | Not read. `ubis doctor` says so |

[Compatibility](docs/audit/COMPATIBILITY_MATRIX.md) says exactly what is tested with each.
[Integration](docs/integration.md) has the steps for editors, CI, build tools and agents.

### VS Code

In any project, the extension shows findings while you type and corrects them, shows the rules behind a
class, finds where it is used and renames it everywhere. See [docs/editors.md](docs/editors.md).

## Recipes, if you want them

Checking finds mistakes, but cannot know which combinations you wanted. If you write a component as a *recipe*, in a
`.ubis.css` file, Ubis knows. This is optional: nothing above needs it. The rest of such a file is ordinary CSS.

A component with its variants:

```css
@recipe button {
  @axis tone(primary, danger) default(primary);

  border-radius: var(--radius-md);

  @variant tone(primary) { background-color: var(--color-primary); }
  @variant tone(danger)  { background-color: var(--color-danger); }

  &:disabled { opacity: 0.6; }
}
```

The recipe is a class, and so is each variant:

```html
<button class="button">Save</button>
<button class="button danger">Delete</button>
```

Now combinations that you did not mean are found.

### Variants that exclude each other, and misspelled ones

```text
$ ubis check --markup src
error[UB4001]: `primary` and `danger` are both values of `tone`
  --> src/page.html:2:33  <button class="button primary danger">a</button>
  --> src/page.html:2:25  <button class="button primary danger">a</button>  (the other one)
  note: the order of classes in markup does not decide
  help: keep one of them

info[UB4002] (possible): `dnager` is not a modifier here, but resembles one
  --> src/page.html:3:25  <button class="button dnager">b</button>
  note: list your other stylesheets in externalCss to make this certain
  help: did you mean `danger`?
```

Classes from other libraries are left alone. Class strings built at runtime are not judged; the generated
`classes("button", { tone: "danger" })` is typed for those.

### Components that set the same property

Here `checkout` combines `button` and `compact`:

```text
$ ubis check
warning[UB2102]: undeclared competing writes in `checkout`: `button` and `compact` both set `padding`
  --> styles/checkout.ubis.css:1:18  @recipe button { padding: 8px 16px; }  (set by `button`)
  --> styles/checkout.ubis.css:2:19  @recipe compact { padding: 4px; }  (also set by `compact`)
  note: both apply to <div class="button compact">
  note: `compact` wins there, by source order
  help: write `@override padding;` in `checkout` to accept this, or set the property there
```

Two components on one element that no recipe combines are a warning, too.

### More about recipes

The generated CSS has plain class names and needs no script in the page. `ubis init` writes a configuration and a sample,
and `ubis compile` the CSS.

Modifiers can be in any order, and leaving one out gives the default. `danger` means nothing to Ubis without
`button`, so modifiers do not leak. The same strings work in every framework, and changing them at runtime needs
no rebuild.

Parts of a component are slots, and a variant of the whole can change them:

```css
@recipe card {
  @axis density(cozy, compact) default(cozy);
  @slot header { padding: 1rem; }
  @variant density(compact) { @slot header { padding: 0.5rem; } }
}
```

```html
<article class="card compact">
  <h2 class="card__header">Half the padding</h2>
</article>
```

Larger projects can:

- give tokens types, `@tokens color { ... }`, so that a length among the colors is an error;
- share files, `@import "../shared/tokens.ubis.css";`
- leave out unused recipes and variants, with `"prune": true`. The report says what was left out, and what was
  kept because its use cannot be read;
- load recipes with the route that needs them, with `"split": true`. Recipes stay together where loading order
  could change the result.

[docs/language.md](docs/language.md) has the whole language and all settings.

### With build tools

`vite-plugin-ubis` compiles on every change, updates the page without losing its state, and shows
mistakes in Vite's overlay; see [packages/vite](packages/vite/README.md). With others, run `ubis watch` next to the dev
server and `ubis compile` before a build. [examples/bundlers](examples/bundlers/build.mjs) does it with webpack, Rspack,
esbuild and PostCSS.

## What it does not do

- **It is no CSS framework**: no finished components, no utility classes, no way of working that you have to follow.
- **It does not see the page.** Class names put together at runtime, styles from scripts, and stylesheets it was not given
  are outside of what it knows. Where it cannot tell, it says so.
- **A valid value that is not what you meant is no mistake for it**, nor is text that overflows or has too little contrast.
- **It is no minifier.** Safe rewrites save under 0.05% on Bootstrap and Bulma. [Measurements](docs/benchmarks.md).
- **It does not replace a linter's rules about style.** Stylelint has many, and finds almost as many
  [mistakes in values](docs/evaluation.md).
- **It is new.** It has no users to learn from, and whether its findings help more than they annoy has not been tested with
  real teams.

## What is ready

| | State |
| --- | --- |
| The compiler and all commands above | Work. Tested in Chromium, Firefox and WebKit, also with random styles and pages |
| Plain HTML, React, Next.js, Vue, Svelte, SolidJS, SibuJS, Astro, Angular | Tested with an example each, in the same browsers |
| webpack, Rspack, esbuild, PostCSS | Tested with one page, built for production, in the same browsers |
| Nuxt, SvelteKit, SolidJS 2 | Not tested |
| [Playground](https://hexplus.github.io/ubis/) | Works in the three browsers, for one stylesheet and one page |
| [npm packages](https://www.npmjs.com/package/ubis-cli): `ubis-cli`, `vite-plugin-ubis` | Version 0.1.0. Tried on Windows, macOS and Linux |
| VS Code extension | Works, built from this repository. Not on the Marketplace |
| Other editors | Can start `ubis lsp`, but none has been tried |
| `prune` and `split` | Work. Tried on random projects, not on a real one |

[docs/status.md](docs/status.md) has the versions, the known limits and what comes next.

## Documentation

| Question | |
| --- | --- |
| How do I find problems in CSS that I have? | [Checking](docs/checking.md), [all diagnostics](docs/diagnostics.md) |
| How do I correct them? | [Correcting](docs/corrections.md), [renaming](docs/renaming.md) |
| Why does this element look like that? | [`explain`](docs/explain.md) |
| How do I add Ubis to a project? | [Integration](docs/integration.md), [editors](docs/editors.md), [AI agents](docs/agents.md) |
| How do I keep changes from breaking things? | [Only new findings](docs/checking.md#only-what-is-new), [impact](docs/impact.md), [verifying](docs/verifying.md) |
| What do recipes add? | [Language and settings](docs/language.md), [moving a component](docs/migration.md) |
| How far can I trust it? | [What the answers mean](docs/confidence.md), [evaluation](docs/evaluation.md), [status and limits](docs/status.md), [compatibility](docs/audit/COMPATIBILITY_MATRIX.md), [measurements](docs/benchmarks.md) |
| How does it work? | [Architecture](docs/architecture.md), [cascade model](docs/cascade-model.md), [safety model](docs/safety-model.md), [decisions](docs/adr) |
| Where is it going? | [Vision](docs/vision.md), [plan](docs/audit/IMPLEMENTATION_PLAN.md), [open work](docs/audit/IMPLEMENTATION_TRACKER.md), [prior art](docs/prior-art.md), [releasing](docs/releasing.md) |

To work on Ubis, read [AGENTS.md](AGENTS.md). [llms.txt](llms.txt) tells an agent how to use it.

## Development

```sh
cargo test --workspace
```

The browser tests compare what Ubis claims with real browsers. They need Node 22 or later:

```sh
rustup target add wasm32-wasip1    # for the playground
cargo build --release && cargo build --release -p ubis-cli --example oracle
for d in react-vite vite-frameworks next astro angular bundlers; do (cd examples/$d && npm ci); done
cd tests/browser && npm ci && npx playwright install && npm test
```

`SEED=n` tries other random inputs. A longer fuzz run:
`FUZZ_SEED=n FUZZ_RUNS=100000 cargo test --release -p ubis-cli --test fuzz`.

`node tools/build-playground.mjs` builds the playground into `playground/dist`, for any web server.

The extension has [tests of its own](docs/editors.md#vs-code).

## License

[MIT](LICENSE)
