# Renaming

`ubis rename` gives a class, an ID, a custom property or an animation another name, in every stylesheet, component,
page and script of a project. It needs no configuration.

```text
$ ubis rename .btn .button
--- a/src/app.css
+++ b/src/app.css
@@ -1,2 +1,2 @@
-.btn { padding: 1rem; }
-.btn:hover, .toolbar > .btn { color: red; }
+.button { padding: 1rem; }
+.button:hover, .toolbar > .button { color: red; }

--- a/src/page.jsx
+++ b/src/page.jsx
@@ -1,8 +1,8 @@
 const styles = { base: "btn" };
 
 export const Save = ({ kind, on }) => (
-  <button className={clsx("btn", { active: on })}>
+  <button className={clsx("button", { active: on })}>
     <i className={`btn-${kind}`} />
   </button>
 );
-document.querySelector(".btn").classList.add("active");
+document.querySelector(".button").classList.add("active");

not changed, look at these:
  src/page.jsx:1:25 `btn`: a string has this word
changed 5 place(s) of `.btn` in 2 file(s); 1 left to you
```

```sh
ubis rename .btn .button --dry-run      # print the changes, write nothing
ubis rename .btn .button --possible     # change also what only may be the class
ubis rename "#top" "#start"             # an ID
ubis rename --gap --space               # a custom property
ubis rename "@spin" "@turn"             # an animation
ubis rename .title .name --of src/card.module.css
ubis rename .btn .button --format json  # for programs
```

In [editors](editors.md), rename the word under the cursor.

## What is certain

A place is changed if it certainly means this name:

- selectors, also in `@scope`, `:global()` and `[class~="btn"]`; `@apply`, `composes`, `@keyframes`, `animation`,
  `var()`, `@property`, the parameters of `@function`, and `@container style()`
- `--gap` in `style` attributes, also with expressions, and `style:--gap` in Svelte
- `class` and `className`, the strings and conditions in them, and variables that go nowhere else; `class:btn` in
  Svelte and lists in Vue
- `id`, `for`, `href="#top"`, `aria-labelledby` and other attributes for IDs
- in scripts, `classList`, `querySelector`, `closest`, `matches`, `getElementById`, `getElementsByClassName`,
  `setProperty`, and the methods of jQuery for classes
- `styles.btn` and `styles["btn"]`, where `styles` is imported from a CSS Module

## What is not

These are listed and stay as they are:

| Place | With `--possible` |
| --- | --- |
| Another string or attribute that has the word, such as `{ base: "btn" }` or `data-target=".btn"` | Changed |
| `` `btn-${size}` `` or `"btn-" + size`, which can become the name | Stays |
| `[class^="btn"]`, which looks at the text of the attribute | Stays |
| `const kinds = { btn: on }` or `kinds.btn = on`, where `kinds` may give classes | Changed |
| `<Transition name="fade">` in Vue and `classNames="fade"` in React, for `.fade-enter-active` | Stays |
| `styles[name]`, which may take any name of a CSS Module | Stays |
| `require()`, `import()` and `export … from` with a CSS Module, which are not followed | Stays |
| CSS that a tool wrote, with a [source map](checking.md#what-is-read): the line names the file to change | Stays |

Comments, text between tags, and addresses of files are not looked at. Sass, Less and other languages for styles are not
read, nor are pages in MDX, PHP, Pug and other languages for templates; a note says how many of their files there are.
Names in SVG files, in files that git ignores, in databases and on other sites are not known.

## What it refuses

- A name that no stylesheet has. It may come from a package, such as `p-4` of Tailwind.
- A new name that exists already: the two would become one.
- A new name that cannot be written everywhere, such as one with a space or a quote.
- The class of a recipe. Rename it by hand.

As with [`ubis fix`](corrections.md#what-is-written), nothing is written to files with changes that are not committed,
unless you say `--allow-dirty`.

## Names of one file

A class in a CSS Module is another one than the same name elsewhere. So is a class that only styles of components
have, in Svelte and Astro, or with `scoped` in Vue. If there is a class for all files, that one is meant. If not, and
several files have one of their own, `--of FILE` says which.

`$style` in Vue is not followed.

## What is promised

A page looks the same afterwards, or something is listed. [A test](../tests/browser/rename.test.mjs) renames names in
random pages with scripts and compares them in three browsers. It cannot test what it does not write: an unusual way
to put a name together may go unnoticed.
