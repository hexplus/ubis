# Checking a project

`ubis check` reads a project as it is. It needs no configuration, no recipes and no build:

```text
$ ubis check
warning[UB0004] (possible): no tested browser knows the property `backgroud`
  --> src/app.css:3:9  .card { backgroud: white }
  help: did you mean `background`?

warning[UB5001] (possible): `p-4` does nothing here: `p-8` sets the same and wins
  --> src/index.html:2:17  <p class="p-8 p-4">Hello</p>
  --> src/app.css:2:8  .p-8 { padding: 2rem }  (this wins)
  --> src/app.css:1:8  .p-4 { padding: 1rem }  (over this)
  note: it comes later in the stylesheet; the order of classes in markup does not decide
  help: remove `p-4`, or `p-8` if that is the one you did not mean

1 stylesheet(s) and 1 file(s) with markup: 0 error(s), 2 warning(s), 0 note(s)
```

It writes nothing, runs nothing of the project except `git ls-files`, and sends nothing anywhere.

```sh
ubis check                        # everything below this directory
ubis check src dist/app.css       # only these files and directories
ubis check --notes                # also what is only worth knowing
ubis check --strict               # warnings fail the command too
ubis check --format json          # or sarif
```

If `ubis.config.json` has an `input`, `ubis check` without paths checks those [recipes](language.md) and their
markup. `ubis check .` checks the whole project, recipes included.

## What is read

- **CSS**: `.css` files, and what they import from the project.
- **Styles in HTML, Vue, Svelte and Astro**: `<style>` elements, and `style` attributes in quotes.
- **Classes** in HTML, JSX, TSX, JS, TS, Vue, Svelte and Astro: strings, conditions, templates, and lists and
  objects in functions such as `clsx`.
- **Recipes** in `.ubis.css` files.

In a git repository, files that git ignores are left out. Without git, directories such as `dist`, `build` and
`vendor` are. `node_modules` and minified files are left out too. All of them are read when you name them.

The last lines of the output say what was not read, and why. The important case is a language that compiles to CSS:
Ubis does not read Sass or Less, and does not know what Tailwind makes of a class. Name the CSS that comes out:

```sh
ubis check . dist/app.css
```

At-rules and names that only another tool understands, such as `@apply`, `:global()` or `v-bind()`, are not findings.

## What is found

| | |
| --- | --- |
| Names, values, conditions and at-rules that browsers discard | [UB0001 to UB0014](diagnostics.md#all-codes) |
| Rules that repeat, never match, or use what is not defined | [UB3001 to UB3006](diagnostics.md#all-codes) |
| Classes that do nothing on an element | [UB5001](diagnostics.md#classes-without-effect-ub5001) |
| Wrong use of recipes | [UB4001 to UB4007](diagnostics.md#markup-ub4001-to-ub4007) |

[`ubis fix`](corrections.md) corrects some of them. To leave out one finding, or a kind of finding, see [ignoring findings](diagnostics.md#ignoring-findings).
