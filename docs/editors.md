# Editors

`ubis lsp` is a language server: a program an editor starts and asks about the open files. It reads
the same `ubis.config.json` as the command line, so both report the same. Builds do not need it.

## What it does

| | In `.ubis.css` | In HTML, JSX, TypeScript, Vue, Svelte, Astro |
| --- | --- | --- |
| Findings while typing | All of `ubis check` | For files under `markup` in the configuration |
| Completion | Directives, recipes, axes, values, slots, tokens | Classes, inside class strings |
| Hover | What a name is, and its styles or value | The same, for classes |
| Go to definition | Yes, and from `@import` to the file | From a class to its rule |
| Quick fix | Every [correction](corrections.md); ignoring a finding | Misspelled classes |
| Outline | Yes | |

- Files are checked as the editor has them, before they are saved.
- A folder can hold several projects. A stylesheet shared by several is shown as the nearest one sees it.
- A stylesheet that belongs to no configuration is checked with the others in its directory.
- Findings in stylesheets appear for every file of the project, markup only while it is open. Run
  `ubis check` for everything.

Not supported: renaming, finding references, and formatting.

## VS Code

The extension is in [editors/vscode](../editors/vscode/README.md). It is not published. To build and
install it:

```sh
cd editors/vscode
npm ci
npm run package
code --install-extension dist/ubis.vsix
```

It adds highlighting, and completion, hover and colors for ordinary CSS in `.ubis.css` files.
`npm test` runs it in a VS Code that is downloaded for that purpose; build `ubis` first.

## Other editors

Any editor with support for the Language Server Protocol can start `ubis lsp` on standard input and
output. For example, in Neovim 0.11 or later:

```lua
vim.filetype.add({ pattern = { [".*%.ubis%.css"] = "ubis" } })
vim.lsp.config("ubis", {
  cmd = { "ubis", "lsp" },
  filetypes = { "ubis", "html", "javascriptreact", "typescriptreact", "vue", "svelte", "astro" },
  root_markers = { "ubis.config.json" },
})
vim.lsp.enable("ubis")
```

This example has not been tried. The server leaves ordinary CSS to the editor. For clients that have a
CSS library, the request `ubis/css` with `{ textDocument: { uri } }` returns an open stylesheet as plain
CSS in which every position is unchanged.

## Speed

Measured on 24 December 2026 on Windows 11 with an Intel i7-12650H and a release build, changing one file of a
project. Median of twenty changes:

| Recipes | Completion after a change | Findings after a change |
| --- | --- | --- |
| 100 | 18 ms | 18 ms |
| 1,000 | Under 1 ms | 0.3 s |
| 2,000 | Under 1 ms | 0.5 s |

If the last check took less than 60 ms, a change is checked before completion answers. In larger projects,
completion answers from the state before the change, and the check starts after a pause of 120 ms in typing.
