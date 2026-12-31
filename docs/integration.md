# Adding Ubis to a project

Each step works without the others. None needs recipes, and none changes how you write or build CSS. [Get
started](../README.md#get-started) says how to install Ubis. If it is only in the project, write `npx ubis` for `ubis`.

## 1. Look

```sh
ubis check
ubis doctor
```

`check` lists [what is wrong](checking.md). `doctor` says which files are read, and what would help for the others.

If your CSS is built, name the result too. Ubis does not run Sass or Tailwind:

| You use | Do this |
| --- | --- |
| CSS, CSS Modules | Nothing |
| Tailwind | Build once, then `ubis check . dist/app.css`. Without it, Ubis does not know what the classes do |
| Bootstrap or another package | `ubis check . node_modules/bootstrap/dist/css/bootstrap.css` |
| Sass, Less, PostCSS | Build with source maps, then `ubis check . dist/app.css`. Findings name the file that you wrote |
| styled-components, Emotion | Styles in scripts are not read. If a build extracts them into a file, name that file |

## 2. Correct

```sh
ubis fix --dry-run        # what is safe
ubis fix --interactive    # ask for each suggestion
```

For what is meant as it is, [ignore it](diagnostics.md#ignoring-findings) with a reason, or change the severity of a code in
`ubis.config.json`:

```json
{ "severity": { "UB3001": "off" } }
```

To hear also of what one of your browsers does not have, [name them](diagnostics.md#browsers-of-a-project-ub0015).

## 3. Keep new mistakes out

In CI, fail only for what a branch adds. The old findings can wait. For GitHub Actions, with `ubis-cli`
in the project:

```yaml
- uses: actions/checkout@v7
  with:
    fetch-depth: 0
- run: npm ci
- run: npx ubis check --strict --since origin/main
```

Without git history, [a file of known findings](checking.md#only-what-is-new) does the same. `--format sarif` writes what code
scanning services read.

For a change that should not be visible, such as a cleanup, add:

```sh
ubis verify --since origin/main
```

It fails if a stylesheet is [not proven to be the same](verifying.md).

## 4. Where people work

- **Editors:** `ubis lsp`, and an extension for VS Code; see [editors](editors.md).
- **AI agents:** `ubis mcp`, or the command line; see [agents](agents.md). A line in the instructions for an agent helps:
  "After changing CSS or classes, run `ubis check --since HEAD`."
- **Before a commit:** `ubis check --since HEAD` shows only mistakes that are not committed yet.

## 5. Recipes, if you want them

For components with variants, [recipes](language.md) say which combinations are meant, and Ubis checks them. [Moving a
component](migration.md) can be done one at a time, next to everything else.
