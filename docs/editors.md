# Editors

`ubis lsp` is a language server: a program an editor starts and asks about the open files. It works in any project,
with or without `ubis.config.json`, and reports the same as the command line. Builds do not need it.

## What it does

| | In CSS, HTML, JSX, scripts, Vue, Svelte, Astro | For recipes, in `.ubis.css` and markup |
| --- | --- | --- |
| Findings while typing | All of [`ubis check .`](checking.md) | The same, by the settings of the project |
| Quick fix | Every [correction](corrections.md); in CSS, ignoring a finding | The same |
| Hover | The rules of a class, an ID or an animation, or the values of a custom property, from all files, and how often it is used | What a name is, and its styles or value |
| Go to definition | From a class to its rules, from `var()` to the values, from `styles.name` to the CSS Module | The same, and from `@import` to the file |
| Find references | Yes, across all files | |
| Rename | Yes, across all files; see [renaming](renaming.md) | |
| Completion, outline | | Directives, recipes, axes, values, slots, tokens; classes inside class strings |

- Files are checked as the editor has them, before they are saved.
- Findings in ordinary files appear while they are open. Run `ubis check` for everything. In `.ubis.css` they appear
  for every file of the project.
- Notes, which `ubis check` only counts, are shown as hints.
- If a folder is no project, that is, it has no `package.json` and no `ubis.config.json` and is not in a git
  repository, only open files are read.
- For ordinary files, `severity`, `browsers` and `exclude` are taken from the `ubis.config.json` in the folder that is open.
- References begin with the places that are certain. After them come strings that have the same word.
- Renaming changes what is certain. If the editor can ask about single changes, as VS Code does, it asks about the
  others; if not, they stay. A message lists the places that need a look.
- A folder can hold several projects with recipes. A stylesheet shared by several is shown as the nearest one sees it.
  One that belongs to no configuration is checked with the others in its directory.

Not supported: formatting, and completion in ordinary CSS.

## VS Code

The extension is in [editors/vscode](../editors/vscode/README.md). It is not published. To build and
install it:

```sh
cd editors/vscode
npm ci
npm run package
code --install-extension dist/ubis.vsix
```

It adds highlighting, and completion, hover and colors for ordinary CSS in `.ubis.css` files. In `.css` files, VS Code
reports unknown properties, too; `"css.lint.unknownProperties": "ignore"` leaves them to Ubis, which can correct them.
With `"ubis.ordinaryCss": false`, only recipes are looked at.

`npm test` runs it in a VS Code that is downloaded for that purpose; build `ubis` first.

## Other editors

Any editor with support for the Language Server Protocol can start `ubis lsp` on standard input and
output. For example, in Neovim 0.11 or later:

```lua
vim.filetype.add({ pattern = { [".*%.ubis%.css"] = "ubis" } })
vim.lsp.config("ubis", {
  cmd = { "ubis", "lsp" },
  filetypes = { "ubis", "css", "html", "javascriptreact", "typescriptreact", "vue", "svelte", "astro" },
  root_markers = { "ubis.config.json", "package.json", ".git" },
})
vim.lsp.enable("ubis")
```

This example has not been tried. An editor that wants nothing about ordinary CSS sends `{ "ordinaryCss": false }` as
`initializationOptions`. For clients that have a CSS library, the request `ubis/css` with `{ textDocument: { uri } }`
returns an open `.ubis.css` file as plain CSS in which every position is unchanged.

## Speed

Measured on 24 December 2026 on Windows 11 with an Intel i7-12650H and a release build, changing one file of a
project. Median of twenty changes:

| Recipes | Completion after a change | Findings after a change |
| --- | --- | --- |
| 100 | 18 ms | 18 ms |
| 1,000 | Under 1 ms | 0.3 s |
| 2,000 | Under 1 ms | 0.5 s |

In projects without recipes, measured the same way on public ones; the pause after typing is included:

| Project | Files in git | Findings after a change | Hover after a change |
| --- | --- | --- | --- |
| Taxonomy | 188 | 0.13 s | 0.02 s |
| VitePress | 706 | 0.15 s | 0.06 s |
| AdminLTE, with 9 MB of generated CSS and HTML | 619 | 0.62 s | 0.38 s |

Later questions about names take a few milliseconds, as long as nothing changes.

If the last check took less than 60 ms, a change is checked before completion answers. In larger projects,
completion answers from the state before the change, and the check starts after a pause of 120 ms in typing.
