# Migrating an existing project

For projects with plain CSS, CSS Modules or Tailwind. Each step is useful on
its own, and you can stop after any of them.

**1. Look, change nothing.** Build your project and analyze the CSS it ships:

```sh
ubis analyze dist/assets
ubis explain --css dist/assets/app.css --class btn --property padding-left
```

UB3001 and UB3003 are safe cleanups. UB3004 often lists variables that scripts set. `explain` can also take the
element from an HTML file, which leaves less open; see [its options](explain.md).

**2. Optionally optimize.** Read the report first. Expect small savings; run your usual
minifier as well.

```sh
ubis optimize --input dist/app.css --dry-run
ubis optimize --input dist/app.css --out dist/app.opt.css
```

**3. Move one component.** Pick something with variants, such as a button.

- *From CSS Modules:* `.button` becomes the recipe body, and `.primary`, `.large` become
  `@variant` blocks. Replace the class expression with a string such as `"button primary"`.
- *From Tailwind:* write the declarations the utilities stood for and keep using your
  `--color-*` variables. Tailwind puts utilities in a layer, so unlayered recipes override
  them. If utilities should be able to adjust recipes, declare the order in your own CSS and
  compile with `--layer components`.

```sh
ubis compile --input styles --out-dir src/generated
```

Import `generated/ubis.css` once, at the application's root, after existing styles. Run the
compile step before your bundler's dev and build commands, or use the
[Vite plugin](../packages/vite/README.md).

**4. Compose.** When two recipes meet on one element, use `@compose` and settle any
[UB2102](diagnostics.md): set the property in the composing recipe, or accept the order with `@override`.

**5. Check the markup.** `ubis check --markup src` in continuous integration finds conflicting
modifiers. List your existing stylesheets under `externalCss` so that misspellings fail with
`--strict` too. The [VS Code extension](editors.md) shows the same findings while you type.

If existing CSS already defines `.button`, compile with `--namespace acme` and write
`acme-button`, or remove the old rule in the same change.

**6. Later, leave out what is unused.** Once all class names are in files that Ubis reads,
[`prune`](language.md#leaving-out-what-is-unused) removes recipes and variants that nothing uses. Read what it
reports before you ship the result: it was tried on random projects, not on a real one.

There is no automatic converter.
