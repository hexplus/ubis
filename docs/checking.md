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

It writes nothing, unless you ask for a [file of known findings](#only-what-is-new). It runs no code of the project, only
`git`, to list files and to read earlier ones. It sends nothing anywhere.

```sh
ubis check                        # everything below this directory
ubis check src dist/app.css       # only these files and directories
ubis check --notes                # also what is only worth knowing
ubis check --strict               # warnings fail the command too
ubis check --format json          # or sarif
ubis check --since main           # only what is new
ubis check --browsers webkit      # also what Safari does not have: see UB0015
```

If `ubis.config.json` has an `input`, `ubis check` without paths checks those [recipes](language.md) and their
markup. `ubis check .` checks the whole project, recipes included.

## What is read

- **CSS**: `.css` files, and what they import from the project.
- **Styles in HTML, Vue, Svelte and Astro**: `<style>` elements, and `style` attributes in quotes.
- **Classes** in HTML, JSX, TSX, JS, TS, Vue, Svelte and Astro, also in `.mjs`, `.cjs`, `.mts` and `.cts` files: strings,
  conditions, templates, and lists and objects in functions such as `clsx`.
- **Recipes** in `.ubis.css` files.

In a git repository, files that git ignores are left out. Without git, directories such as `dist`, `build` and
`vendor` are. `node_modules` and minified files are left out too. All of them are read when you name them.

The last lines of the output say what was not read, and why. The important case is a language that compiles to CSS:
Ubis does not read Sass or Less, and does not know what Tailwind makes of a class. Name the CSS that comes out:

```sh
ubis check . dist/app.css
```

`ubis doctor` finds out what this means for a project. It names CSS that a build wrote and git ignores, packages with
styles that Ubis does not read, such as Tailwind or styled-components, and source maps that are missing. Where
something has to be corrected first, such as a path in the configuration, it ends with 1.

### Leaving out directories

For old code, or code of others in the repository, list files or directories in `ubis.config.json`:

```json
{ "exclude": ["legacy", "src/print.css"] }
```

`check`, `fix` and [editors](editors.md) then report nothing in them. `check` counts what it left out as ignored. The files are
still read, because others can use their classes and variables. So `impact` and `rename` look at them too, and `rename`
changes them. A path that you name, as in `ubis check legacy`, is checked all the same.

### CSS that a tool wrote

If that CSS has a [source map](https://tc39.es/ecma426/), findings also name the place in the file that you wrote. Here,
from `sass src/app.scss dist/app.css`:

```text
$ ubis check . dist/app.css
warning[UB0004] (possible): no tested browser knows the property `backgroud`
  --> dist/app.css:2:3  backgroud: red;
      from src/app.scss:3:15  @mixin card { backgroud: $brand; }
  help: did you mean `background`?
```

The map can be in the CSS or in a file next to it; maps on other servers are not fetched. Addresses such as
`webpack://app/./src/a.css` are looked up from the nearest `package.json` that has such a file. Some compilers only record where
a rule begins. Then it says, for example, `from src/app.scss:3, or below`. In JSON, a location has an `origin`. In SARIF,
the source is the main location, because services show findings only in files of the repository. `explain` and `fix` name
the source too, but `fix` does not change it.

At-rules and names that only another tool understands, such as `@apply`, `:global()`, `v-bind()`, `@value` and
`:export` of CSS Modules, or `--color-*: initial` in `@theme`, are not findings.

## What is found

| | |
| --- | --- |
| Names, values, conditions and at-rules that browsers discard | [UB0001 to UB0014](diagnostics.md#all-codes) |
| Rules that repeat, never match, or use what is not defined | [UB3001 to UB3006](diagnostics.md#all-codes) |
| Classes that do nothing on an element | [UB5001](diagnostics.md#classes-without-effect-ub5001) |
| Names that a CSS Module does not have | [UB5002](diagnostics.md#css-modules-ub5002) |
| Wrong use of recipes | [UB4001 to UB4007](diagnostics.md#markup-ub4001-to-ub4007) |

## Only what is new

A project that starts with Ubis has findings already. There are two ways to see only new ones.

**Compared with another commit.** On a branch, where `src/app.css` got a first line, and an old mistake moved down:

```text
$ ubis check --since main
warning[UB0004] (possible): no tested browser knows the property `widht`
  --> src/app.css:1:8  .new { widht: 1px }
  help: did you mean `width`?

1 stylesheet(s) and 0 file(s) with markup: 0 error(s), 1 warning(s), 0 note(s)
not shown: 1 known finding(s)
```

Ubis checks the project twice: as it is now, with changes that are not committed, and as it was where the branch left
`main`. It checks out nothing. All files are checked, not only those that changed, because a change in a stylesheet can
make a class useless in a page that nobody touched.

In continuous integration, the history has to be there. For GitHub Actions, that is `fetch-depth: 0` of
`actions/checkout`, and then:

```sh
ubis check --strict --since origin/main
```

`--since` always checks a whole project, or the paths that you name, also where `ubis check` alone would check the
[recipes](language.md) of a configuration.

**Compared with a file.** This needs no git:

```sh
ubis check --baseline ubis-known.json --update-baseline   # write what is there now
ubis check --strict --baseline ubis-known.json            # fail only for the rest
```

Commit the file, and write it again after you have corrected something. Otherwise the same mistake can come back in the
same file without being noticed.

Known findings are left out of every format, and do not count for the exit code. In JSON, `known` says how many there
are. With both ways:

- A finding is known by its code, its file and its message, not by its line. If a file has more of the same than before,
  those on lines that were not there are shown.
- If one is corrected and the same mistake is made elsewhere in the same file, it is not shown.
- In a file with a new name, all findings are new.
- With `--since`, the present `ubis.config.json` is used for both. A file that git ignores, such as a stylesheet from a
  build, has no earlier version: it is taken as it is now, so what is wrong in it is not shown.

## Correcting and ignoring

[`ubis fix`](corrections.md) corrects some of them. To leave out one finding, or a kind of finding, see [ignoring findings](diagnostics.md#ignoring-findings).
