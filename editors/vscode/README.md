# Ubis for VS Code

Support for `.ubis.css` files and for the classes they define in HTML, JSX, Vue, Svelte and Astro:

- the same findings as `ubis check`, while you type, with a fix for misspelled names
- completion of recipes, axes, values, slots and tokens, in styles and in `class` attributes
- the styles behind a class when you point at it, and a jump to where they are written
- an outline, highlighting and color swatches; ordinary CSS completes as it does in `.css` files

## The program

The extension needs the `ubis` program and uses the first of these:

1. the setting `ubis.path`
2. the package `ubis-cli` in a workspace folder
3. the command `ubis` on your PATH

On Windows, a global npm install makes a script, not a program; set `ubis.path` to the `ubis.exe` in that package.

The extension does not run in restricted mode, because it starts a program that the workspace can choose. **Ubis: Restart Language Server** starts the program again, for example after an update.

Findings come from `ubis.config.json`. Files that belong to no configuration are checked together with the other `.ubis.css` files in their directory.
