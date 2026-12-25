# The `.ubis.css` language

A `.ubis.css` file is CSS with a few more at-rules. Ordinary CSS in it passes through unchanged.

| At-rule | Adds |
| --- | --- |
| `@tokens`, `@theme` | [Custom properties with types](#token-types), and other values for them |
| `@recipe` | A component, used as a [class](#using-a-recipe) |
| `@axis`, `@variant` | Its variants |
| `@slot` | Its [parts](#slots) |
| `@compose`, `@override` | [Combinations](#composition) of components |
| `@import` of a `.ubis.css` file | [Other files](#importing) |

Files are UTF-8. All input files share one namespace, and their order is path order, except that a
file comes after those it [imports](#importing).

## Grammar

```text
tokens    = "@tokens" [type] "{" (custom-property ":" value ";")* "}"
theme     = "@theme" name [media-feature] "{" (custom-property ":" value ";")* "}"
recipe    = "@recipe" name "{" (directive | css)* "}"
directive = "@axis" name "(" value ("," value)* ")" ["default" "(" value ")"] ";"
          | "@variant" (name "(" value ("," value)* ")")+ "{" (slot | css)* "}"
          | slot
          | "@compose" name ("," name)* ";"
          | "@override" property ("," property)* ";"
slot      = "@slot" name "{" css* "}"
type      = "color" | "length" | "percentage" | "number" | "time" | "angle" | "flex"
name      = lower-case kebab-case        value = letters, digits, "-", "_"
css       = declaration | nested rule | @media | @supports | @container | @starting-style
```

The only directive that nests is a slot inside a variant. Syntax that browsers would
silently discard is an error in these files. Properties, values and selectors that no browser knows are
[warnings](diagnostics.md#names-and-values-ub0004-to-ub0008). The value of a token is only checked if the token
[has a type](#token-types).

## Token types

```css
@tokens color { --color-primary: #2457d6; --color-accent: var(--color-primary); }
@tokens length { --space-2: 0.5rem; }
```

A custom property has no type in CSS, so a wrong one shows only when the declaration that uses it is
dropped. With a type, a value that is certainly something else is an error (UB1207), in themes too.
`calc()`, `var()` with a fallback, and references to tokens without an evident type are accepted.
Without a declared type, one that is evident from the value is still used where possible.

Either way, a token used where its type cannot be, such as a color in `padding`, is reported as
UB1208.

## Importing

```css
@import "../shared/tokens.ubis.css";
```

This adds the file to the compilation, before the importing one. It is read once, however often it is
imported. There is no scoping: names are shared by all files with or without imports, so import a file
because it is needed and might not be in the input, or to fix the order.

The path is relative to the importing file. Imports cannot have conditions or layers, and cannot form
a circle. A file outside the working directory and the configured inputs is not read. Imports of
ordinary CSS stay in the output as they are.

## Emitted CSS

Order: `@import`, `@namespace` and `@layer a, b;` statements; tokens; themes; recipes;
then the remaining plain CSS in source order. Plain CSS therefore overrides a recipe at
equal specificity.

| Source | Selector |
| --- | --- |
| `@tokens` | `:root` |
| `@theme dark` | `[data-ubis-theme="dark"]` |
| `@theme dark (feature)` | also `:root:not([data-ubis-theme])` inside `@media (feature)` |
| `@recipe button` | `.button` |
| `@slot header` in `card` | `.card__header` |
| `@slot header` in a variant of `card` | `.card__header:where(...)`; see [slots](#slots) |
| `@variant tone(danger)` | `.button:where(.danger, .tone\:danger)` |
| `@slot header` again, for [deep nesting](#slots) | `.card__header` in `@container style(--ubis-card-1: 1)` |
| the default variant | `.button:where(:not(.secondary, .tone\:secondary, ...))` |

One rule is emitted per definition, never one per combination.

## Using a recipe

```html
<button class="button">            <!-- every default -->
<button class="button danger lg">  <!-- any order -->
<button class="button tone:danger size:lg">
```

**Modifiers** are the values of the axes. They only act together with their recipe's class.
Each can be qualified with its axis, `tone:danger`, which is always accepted.

**Ambiguous modifiers** must be qualified. If two axes of a recipe share a value, or a value
is also the class of a recipe or slot, only the qualified form exists, and UB1109 says so. If composed
recipes give one short modifier different meanings, UB1304 says so.

**Defaults** apply when no other value of the axis is present; writing the default changes
nothing. An axis without a default can have no value.

**Two values of one axis** on an element, `button primary danger`, are a mistake, and the order
in the class string does not settle it. The compiler assumes it does not happen;
`ubis check --markup` reports it as UB4001. If it happens anyway, the default does not
apply, and among the others the variant defined last wins.

**Changing classes at runtime** works without a rebuild, because every variant is in the CSS, unless
you choose to [leave out what is unused](#leaving-out-what-is-unused).

**Namespace.** `--namespace acme` gives `.acme-button`. Modifiers stay as they are. Use it when
another library already owns a name such as `.button`.

**Other libraries' classes.** A global rule such as `.danger { ... }` in another stylesheet also
matches `button danger`; Ubis cannot prevent that. `tone:danger` avoids it.

## Slots

A slot is a part of the recipe with a class of its own. Variants can change it:

```css
@recipe card {
  @axis density(cozy, compact) default(cozy);
  @slot header { padding: 1rem; }
  @variant density(compact) {
    gap: 0.25rem;
    @slot header { padding: 0.5rem; }
  }
}
```

```html
<section class="card compact"><h2 class="card__header">...</h2></section>
```

The modifier goes on the recipe's element only. The slot can be at any depth inside it, but not on
that element itself. It has to be declared in the recipe, if only as `@slot header {}`.

**Nested recipes.** A slot follows the nearest recipe around it, so a cozy card inside a compact one
has a cozy header, however deep they are nested. If compact and cozy cards alternate four times or more on the way
in, this needs a browser with style queries: Chrome 111, Safari 18, Firefox 151. In older ones such a slot
looks as if no variant changed it. [ADR 5](adr/0005-slot-variants.md) explains why.

For this, a recipe with such a variant sets custom properties named `--ubis-card-1`, `--ubis-card-2` and so on. Do not
use these names yourself.

`ubis explain --recipe card --slot header --variant density=compact` explains a slot.

## Precedence

**Within a recipe.** Conditions are inside `:where()`, so base, variants and
compound variants have equal specificity and position decides: base, slots, single-axis
variants in source order, compound variants in source order. What a variant says about a slot
comes with that variant. Nested selectors add their
own specificity as usual, so `&:disabled` in the base beats a variant.

**Themes on part of a page.** `var()` inside a custom property is substituted where that
property is declared, so an alias defined on `:root` would not notice a theme further
down. The compiler declares dependent tokens again in each theme.

**Layers.** Nothing is put in a layer unless `--layer` is given, because that changes how
recipes rank against existing CSS.

**URLs.** Relative `url()` references are rewritten to keep pointing at the same file.

## Composition

`@compose a, b;` means the element carries the classes of `a`, `b` and this recipe. The
manifest and helpers list them.

- Order is `a`, `b`, then this recipe. All `@compose` lists together must allow one
  global order; otherwise it is an error.
- If `a` and `b` can both set a property on one element, that is reported as UB2102,
  because the list order decided it and nobody said so.
- `@override padding;` records that the order is intended. Setting the property
  unconditionally in this recipe also settles it.

Recipes that share an axis name share its modifiers, so give both the same values.

## Leaving out what is unused

With `"prune": true`, recipes and variants that the project cannot use are left out. By setting it you
state that **every class name comes from the files under `markup`**: not from a database, a CMS or a
package. All text files there are searched, whatever their type.

- A recipe is left out if its name occurs nowhere, and no recipe that composes it is used.
- A variant is left out if its value occurs nowhere *and* every use of the recipe can be read: plain
  class attributes on elements, and `classes("button", { tone: "danger" })`.

Occurring means anywhere, as anything, so common words are never left out. Digits and capitals make no
difference, because of `h${level}` and `status.toLowerCase()`.

These keep all variants of a recipe: a binding next to its class that cannot be read, or any other mention of
the recipe's name. If only `tone` cannot be read in `classes("button", { tone })`, only the values of `tone`
are kept.

An expression can be read if all of its results are written somewhere:

- choices, `on ? "danger" : "plain"` or `on && "danger"`, also in `:class`, `className` and `element.className`;
- strings put together with spaces between them, `` `button ${on ? "danger" : ""}` `` or
  `["button", tone].join(" ")`, and lists and objects in `:class`, `clsx()` and `classnames()`.

In JavaScript, TypeScript, JSX, `.vue`, `.svelte`, `.astro` and HTML files it is also followed through

- variables whose every value can be read, also as state (`useState`, `createSignal`, `ref`, `$state`);
- tables, `const tones = { ok: "plain", bad: "danger" }` with `tones[state]`, also in each other. Changes that
  can be read add their values;
- functions whose every result can be read, and their parameters, if every call can;
- callbacks of lists, as in `items.map((item) => item.tone)`, and `v-for` and `{#each}`;
- properties of components, `<Button tone="danger">` with `function Button({ tone })`, `defineProps`, `$props()`
  or `Astro.props`, if every use of the component can be read;
- imports of these from other scanned files, by a relative path.

Not followed are React context, `new Map()`, the options API of Vue (`props:`, `data()`, `computed:`), properties of
slots, parameters of methods written as `{ pick(tone) {} }`, `flatMap`, and async functions. What they give counts as
unreadable, so the variants are kept.

Some mentions are known not to be classes:

- The name of a tag, as in `createElement("button")`, `closest("button")` or `el("button", …)`. The last one
  counts if `el` is a function in the same file, or imported by its name from a scanned file, that does
  nothing with its first parameter but give it to `createElement`.
- The text of an `aria-label`, `aria-description` or `aria-valuetext`.

A script that adds classes that cannot be read, as in `classList.add(name)`, keeps everything. One that replaces
them all, as in `element.className = name`, does not: that string has the recipe's name in it, so the place
that names the recipe counts. If a script also asks elements for their classes, everything is kept after all.

`ubis compile` lists what it left out, and what it kept and why. What the search cannot know goes into
`keep`, written like classes: `"keep": ["button danger", "card *"]`, where `*` is every variant.

Only rules disappear. Selectors, the manifest and the helper stay complete, and all checks still cover
all recipes.

## Separate files

With `"split": true`, `ubis.css` has the tokens, themes and plain CSS, and `recipes/` the recipes:

```js
import "./generated/ubis.css";               // once, in the application
import "./generated/recipes/button.js";      // where a button is used
```

`button.js` only imports the stylesheet that has `button`. Without a bundler, link that stylesheet;
the manifest has it as `file`.

Files can load in any order without changing anything, on three conditions that the compiler sees to:

- `layer` must be set. Then recipes rank below all CSS without a layer, whatever loads first.
- Recipes share a file if order can matter between them: one composes the other, or a rule in one,
  such as `> * { margin: 0 }`, can reach an element of the other with equal weight. A recipe that
  everything composes therefore pulls everything into one file.
- `ubis check` reports elements that carry classes from two files that set the same property (UB4007),
  as in `class="button card__action"`. It cannot see class strings built at runtime.

`@import` of ordinary CSS and other rules in the recipes' own layer are errors here (UB1401).

## Generated files

| File | What it is |
| --- | --- |
| `ubis.css`, `ubis.css.map` | The stylesheet, and a map back to the `.ubis.css` files |
| `recipes.js`, `recipes.d.ts` | The helper `classes()`, with types. Using it is optional |
| `ubis.manifest.json` | Recipes, axes and slots as data, for other tools |
| `recipes/` | With `split`: the [separate files](#separate-files). Those that an earlier build wrote and this one does not are deleted |

`classes("button", { tone: "danger" })` returns `"button danger"`, with qualified modifiers where needed and
the classes of composed recipes. It contains no CSS, and markup written by hand works the same.

## Legacy attributes

With `--legacy-attributes`, or `"legacyAttributes": true`, variants can also be chosen with attributes:
`class="ubis-button" data-ubis-tone="danger"`. Both forms work, even on one element:

- A class wins over the attribute of the same axis, also a class that names the default.
  `class="button primary" data-ubis-tone="danger"` is primary, and UB4006 reports the attribute.
- An attribute decides an axis that has no class.
- The class is `ubis-<recipe>` whatever the namespace. If that is also the class of another recipe, as
  with `button` and `ubis-button`, compiling fails with UB1110.

Selectors are longer in this mode. `data-ubis-theme` does not depend on it.

## Configuration

`ubis.config.json` is read from the directory in which a command runs, and paths are relative to that. The Vite
plugin and [editors](editors.md) use the same file. Options on the command line win.

```json
{ "input": ["styles"], "outDir": "generated", "markup": ["src"], "externalCss": [] }
```

No key is required. To compile, Ubis needs `input`, here or as `--input`. An unknown key is an error.

| Key | Type | Meaning |
| --- | --- | --- |
| `input` | List of paths | Files or directories to compile |
| `outDir` | Path | Where output goes; `generated` by default |
| `markup` | List of paths | Files or directories whose class strings `ubis check` reads |
| `externalCss` | List of paths | All other stylesheets the markup uses; `[]` says there are none. See [diagnostics](diagnostics.md#markup-ub4001-to-ub4007) |
| `strict` | Boolean | Warnings fail the command |
| `exclude` | List of paths | Files or directories in which [nothing is reported](checking.md#leaving-out-directories) |
| `browsers` | List of names | Report also [what one of these does not have](diagnostics.md#browsers-of-a-project-ub0015): `chromium`, `firefox`, `webkit` |
| `severity` | Object | How serious a finding is, by its code. See [diagnostics](diagnostics.md#ignoring-findings) |
| `namespace` | Name | Goes before the [class of every recipe](#using-a-recipe) |
| `layer` | Name | The cascade layer for recipes |
| `prune` | Boolean | [Leave out what is unused](#leaving-out-what-is-unused); needs `markup` |
| `keep` | List of classes | Exceptions from `prune` |
| `split` | Boolean | Write [separate files](#separate-files); needs `layer` |
| `legacyAttributes` | Boolean | Also accept [attributes](#legacy-attributes) |
