# Verifying a change

`ubis verify` answers one question about a stylesheet that was changed: does it still give every element the same
styles? It does not matter who changed it: a person, a formatter, a minifier or an AI agent.

```text
$ ubis verify old.css new.css
same: new.css
these stylesheets give every element the same styles as before
```

Here a list of selectors was divided, declarations and rules changed places, and it is proven that no page can show
the difference. Otherwise it says what is in the way:

```text
$ ubis verify old.css other.css
not proven: other.css
  only before  old.css:2:15  .card:hover { color: red }
  only after   other.css:3:15  .card:hover { color: maroon }
  other order  these can be on one element, where the last one wins now:
    other.css:1:9  .note { color: tan }
    other.css:2:32  .card, .panel { color: black }
0 of 1 stylesheets are proven to be the same
```

```sh
ubis verify old.css new.css             # two files, with what they import
ubis verify --since main                # everything that changed since the branch began
ubis verify --since HEAD src            # what is not committed yet, in one directory
ubis verify --since main --format json  # for programs
```

The command ends with 0 if everything is proven to be the same, with 1 if not, and with 2 if it could not run.

**"Not proven" is not "different".** `margin: 0` and `margin: 0px` are the same for a browser and not for Ubis. And
two classes that can be on one element may never be in your pages. "Same" is the answer you can rely on.

## With `--since`

Each file is compared with how it was where the present commit and the named one part, like in
[`ubis check --since`](checking.md#only-what-is-new).

- CSS files are compared one by one. If each is the same, so is the page that loads them.
- Of components and pages, `<style>` is compared. If other parts changed, the file is listed under "changed and not
  compared", which does not change the exit code.
- A new, removed or renamed stylesheet is "not decided", unless it is empty.
- Recipes are "not decided" if they changed. Compile them before and after, and compare the output.
- Sass, Less and styles written in scripts are not read. Compare the CSS that is built from them.

## What makes no difference

- white space, comments, quotes, and zeros that are not needed, as in `0.50px`
- `.a, .b { … }` as two rules, if every browser knows all the selectors
- a declaration that is repeated later, for the same selector under the same conditions
- the order of two declarations, if they cannot be on one element, cannot apply at the same time, set different
  things, set the same value, or if importance, layers or specificity decide between them
- rules with invalid selectors, and which `@keyframes` comes first, if they have different names

## Why it can be relied on

Each stylesheet is taken apart into declarations, each with one selector, its conditions and its layer. Of those that
are repeated only the last counts, because it wins wherever the others apply.

If both stylesheets have the same declarations, one order can be turned into the other by exchanging neighbours, and
only pairs whose order differs are ever exchanged. If no such pair can decide anything by its order, none of these
steps changes a page. This uses the [model of the cascade](cascade-model.md), where "unknown" counts as "can decide".

Besides that, layers have to be named in the same order, and other at-rules, such as `@font-face`, have to be the same.
At-rules that Ubis does not know have to come after the same declarations and layers as before.

A test makes thousands of random stylesheets and changes, and compares the styles of all elements in Chromium, Firefox
and WebKit wherever `ubis verify` says that they are the same.

## Limits

- `revert-rule` depends on how declarations are divided into rules. A stylesheet that uses it is only the same if
  nothing but white space and comments changed.
- A file with a block, string or comment that is never closed is not compared.
- Scripts that read or change rules see every difference.
- Of differences in order, the first 50 are listed.
- What minifiers do to values is not followed: `#ffffff` and `#fff` are different here.
