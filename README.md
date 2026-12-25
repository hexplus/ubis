# Ubis

**A compiler and analyzer for CSS that finds conflicts between styles when you build, not when a user sees them.**

**▶ [Open the playground](https://hexplus.github.io/ubis/)**: paste CSS and HTML, click an element, and see which
declaration wins and why. It runs in your browser: nothing to install, and what you type is not sent anywhere.

You write components with variants in CSS files. Ubis turns them into ordinary CSS with plain class names, checks
the markup that uses them, and says why a declaration wins. It is a command-line program written in Rust, with a
Vite plugin and a VS Code extension.

**Status: early.** What is described here works and is tested, but there is no release yet: you build it from
this repository. See [what is ready](#what-is-ready).

## What it is

Ubis has three parts. The third works without the other two, on any CSS:

1. **A small extension of CSS**, in `.ubis.css` files: components with variants (*recipes*), their parts (*slots*)
   and typed values (*tokens*). The rest of such a file is the CSS you know.
2. **A checker** for these files, and for the class names in HTML, JSX, Vue, Svelte and Astro files.
3. **Tools for the CSS you already have**: `explain` says which declaration wins and why, `analyze` reports
   problems, and `optimize` makes only those rewrites that separate code has confirmed.

It is not

- **a CSS framework**: it brings no finished components and no utility classes;
- **a library in the page**: the output is a stylesheet. A typed helper for class names is optional;
- **a way to scope styles**: class names are global, as in CSS. A
  [namespace](docs/language.md#using-a-recipe) can go before the names of recipes.

## An example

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

## What it tells you

**Variants that exclude each other, and misspelled ones:**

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

**Components that set the same property.** Here `checkout` combines `button` and `compact`:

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

**Why a declaration wins.** For the button that `ubis init` writes (shortened):

```text
$ ubis explain --recipe button --variant tone=danger --property background-color
wins when it applies  background-color: var(--color-danger-hover)
    .button:where(.danger, .tone\:danger):hover  (0,2,0)
    styles/button.ubis.css:52
wins                  background-color: var(--color-danger)
    .button:where(.danger, .tone\:danger)  (0,1,0)
    styles/button.ubis.css:48
    ranks below the one above by specificity
```

For any other CSS, name a page and an element. The stylesheets are those of the page. The state and the window can
be given as well:

```sh
ubis explain --html page.html --select "#save" --property color --state hover --media "width: 800px"
ubis explain --css app.css --class btn --property color
```

If the answer depends on something Ubis was not told, it says on what.
[docs/explain.md](docs/explain.md) has all options, and what the answers mean.

## Does it make CSS safer to write?

Yes, against certain mistakes. Components written as recipes become safer to change, because these show up when you
build:

| Mistake | Reported as |
| --- | --- |
| Two variants that exclude each other, `button primary danger` | Error |
| Broken syntax that browsers would silently skip, such as `color red;`, in a `.ubis.css` file | Error |
| A token whose value is not of its declared type | Error |
| A property, value or selector that no browser knows: `colr: red`, `width: 20`, `:hvoer` | Warning |
| Combined components that set the same property, and nobody decided which wins | Warning |
| A token that does not exist, or a color where a length belongs | Warning |
| A class that looks like a misspelled variant, `dnager` | Note; a warning once `externalCss` lists your other stylesheets |

Warnings fail a build only with `--strict`. Two problems do not arise in the first place: all variants of a recipe
have the same specificity, so they do not outrank each other, and `danger` does nothing in the CSS of Ubis without
its component.

It does not protect you from

- **global names**: a `.danger` rule in another stylesheet still applies to your button. Writing `tone:danger`
  avoids that;
- **what it cannot see**: class names put together at runtime, scripts, and stylesheets it was not
  given;
- **every wrong value**: of mistakes made in published CSS, it finds [over 99%](docs/evaluation.md), but a value that is
  valid and not what you meant is none;
- **design mistakes**: it does not notice that text overflows or has too little contrast.

For CSS without recipes, `ubis check .` finds what browsers discard, repeated rules, and classes that do nothing
on an element. It does not know which combinations you wanted.

## Get started

You need Rust 1.88 or later. In a copy of this repository:

```sh
cargo install --path crates/cli
```

Then, in your project:

```sh
ubis init                  # writes ubis.config.json and styles/button.ubis.css
ubis compile               # writes generated/ubis.css
ubis check --markup src    # checks the styles, and the classes in src
```

Load `generated/ubis.css` like any stylesheet and write `class="button danger"`. In CI, use
`ubis check --strict`: conflicts between components are warnings, and without it only errors fail the command.

| Command | What it does |
| --- | --- |
| `ubis check` | Checks any [project](docs/checking.md): its CSS, and the classes in its markup. Writes nothing |
| `ubis fix` | [Corrects](docs/corrections.md) what is found, where it is proven that browsers show the same, and lists what else could be corrected |
| `ubis rename` | [Renames](docs/renaming.md) a class, an ID, a custom property or an animation in all files, and lists the places that need a look |
| `ubis impact` | Shows [what depends](docs/impact.md) on a class, a custom property, a rule or a file, or on what a branch changed |
| `ubis verify` | [Proves](docs/verifying.md) that a changed stylesheet gives every element the same styles, or says what is in the way |
| `ubis compile`, `ubis watch` | Writes the CSS, a source map, a manifest and a typed helper, once or on every change |
| `ubis explain` | Says which declaration wins for a property, and why |
| `ubis analyze` | Reports on any CSS file, whatever produced it. Never changes it |
| `ubis optimize` | Rewrites any CSS file where a separate verifier confirms that nothing changes |
| `ubis lsp` | Language server for editors |
| `ubis mcp` | The questions above as tools for [AI agents](docs/agents.md). Writes nothing |
| `ubis doctor` | Says what of a project can be read, what cannot, and what would help |

To try Ubis without installing it, use the [playground](https://hexplus.github.io/ubis/). To try it on a project
without adopting it, run `ubis check .` there: it needs no configuration and no recipes. For one with old findings,
`ubis check --since main` shows [only new ones](docs/checking.md#only-what-is-new).

## Recipes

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

## With your tools

**Vite.** The plugin compiles on every change and updates the page without losing its state. Mistakes appear in
Vite's overlay and fail builds. The examples use it from this repository. See
[packages/vite](packages/vite/README.md).

```js
// vite.config.js
import ubis from "vite-plugin-ubis";
export default { plugins: [ubis()] };
```

**Other build tools.** Run `ubis watch` next to the dev server and `ubis compile` before a build, and import the output
like any stylesheet. [examples/bundlers](examples/bundlers/build.mjs) does it with webpack, Rspack, esbuild and PostCSS.

**VS Code.** In any project, the extension shows findings while you type and corrects them, shows the rules behind a
class, finds where it is used and renames it everywhere. See [docs/editors.md](docs/editors.md).

**Frameworks.** The output is plain CSS, so none is required. [examples](examples) has a project for each one
that is tested.

## What is ready

| | State |
| --- | --- |
| The compiler and all commands above | Work. Tested in Chromium, Firefox and WebKit, also with random styles and pages |
| Plain HTML, React, Next.js, Vue, Svelte, SolidJS, SibuJS, Astro, Angular | Tested with an example each, in the same browsers |
| webpack, Rspack, esbuild, PostCSS | Tested with one page, built for production, in the same browsers |
| Nuxt, SvelteKit, SolidJS 2 | Not tested |
| [Playground](https://hexplus.github.io/ubis/) | Works in the three browsers, for one stylesheet and one page |
| Vite plugin, VS Code extension | Work, built from this repository |
| Other editors | Can start `ubis lsp`, but none has been tried |
| npm packages, a release | Do not exist yet |
| `prune` and `split` | Work. Tried on random projects, not on a real one |

[docs/status.md](docs/status.md) has the versions, the known limits and what comes next.

## Where it makes sense

- **Design systems and component libraries.** Buttons, cards and forms with variants, used from more than one
  framework or from none. This is what Ubis is made for.
- **Applications where styles get in each other's way.** Combining components becomes something you write down,
  and what they disagree about is reported.
- **CSS written by coding agents.** An agent does not see the page. `ubis check` and `ubis explain` give it
  answers from the source, also as JSON. [llms.txt](llms.txt) tells it how to write recipes.
- **CSS that nobody dares to change.** `ubis explain` shows what a declaration competes with, and changes nothing.

## When not to use it

- **You want a mature tool.** Ubis is new and unpublished, and has no ecosystem or users to learn from. Whether
  its conflict reports help more than they annoy has not been tested with real teams.
- **You want smaller CSS.** Safe rewrites save under 0.05% on Bootstrap and Bulma, and what you never use stays
  in the output unless you set [`prune`](docs/language.md#leaving-out-what-is-unused).
  [Measurements](docs/benchmarks.md).
- **You like utility classes.** Ubis has none. You name things and write CSS.
- **The project is small.** For a few pages, or components without variants, plain CSS is enough.
- **Class names come from a CMS or a database.** They work, but Ubis cannot check them, and `prune` cannot see them.
- **You need certainty about everything.** Styles from scripts and stylesheets that were not given
  to Ubis can be outside what it knows. Where it cannot tell, it says so.

## Documentation

| | |
| --- | --- |
| Use | [Language and settings](docs/language.md), [`explain`](docs/explain.md), [renaming](docs/renaming.md), [impact](docs/impact.md), [verifying](docs/verifying.md), [diagnostics](docs/diagnostics.md), [editors](docs/editors.md), [AI agents and programs](docs/agents.md), [migrating a project](docs/migration.md) |
| State | [Audit and open work](docs/audit/IMPLEMENTATION_TRACKER.md), [status and limits](docs/status.md), [measurements](docs/benchmarks.md), [evaluation](docs/evaluation.md), [releasing](docs/releasing.md) |
| How it works | [Cascade model](docs/cascade-model.md), [safety model](docs/safety-model.md), [prior art](docs/prior-art.md) |
| For agents | [llms.txt](llms.txt) to use Ubis, [AGENTS.md](AGENTS.md) to work on it |
| Decisions | [Rust](docs/adr/0001-rust.md), [small kernel](docs/adr/0002-kernel.md), [conditions without specificity](docs/adr/0003-zero-specificity-conditions.md), [variants as classes](docs/adr/0004-variants-as-classes.md), [variants of slots](docs/adr/0005-slot-variants.md), [pruning](docs/adr/0006-pruning.md), [splitting](docs/adr/0007-splitting.md), [playground](docs/adr/0008-playground.md), [what browsers accept](docs/adr/0009-validity-from-browsers.md), [no cache](docs/adr/0010-no-cache.md) |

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
