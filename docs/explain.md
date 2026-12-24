# `ubis explain`

Says which declaration wins for one property of one element, and why. It reads the source, so nothing has to be
rendered. "Wins" always means "among the files given". The [playground](https://hexplus.github.io/ubis/) answers the
same question for code that you paste.

There are four ways to say which element is meant:

| | Use it for | Leaves open |
| --- | --- | --- |
| `--recipe button --variant tone=danger` | A component written in `.ubis.css`; `--slot header` for a part of it | What is around it |
| `--css app.css --class btn` | Any CSS, quickly | Everything you do not mention |
| `--css app.css --exact --class btn --parent "div.card"` | Any CSS, with the element described in full | Siblings and children |
| `--css app.css --html page.html --select "#save"` | Any CSS, with a page | The least |

The less you leave open, the fewer rules "may" apply.

## Reading the answer

| Role | Meaning |
| --- | --- |
| wins | Applies to every element that fits the description, and nothing stronger always does |
| wins when it applies | Stronger, but depends on a state, a condition, something you did not mention, or on whether the browser knows every selector in the list |
| overridden | Weaker than the winner |
| undecided | Cannot be ranked against the winner, for one of the reasons above |
| cannot apply | Its selector excludes the element, such as a variant that was not chosen |

With `--css`, rules that need a class or ID you did not give are not listed, only counted, unless they also name
one that you did: for `--class btn`, `.btn.active` is shown and `.sheet` is not.

In `--format json`, `answer` sums it up:

| Answer | Meaning |
| --- | --- |
| `wins` | One declaration, always |
| `unset` | Nothing in these files sets it: the value is inherited, or the browser's default |
| `depends` | One of those listed as winning, or `unset` if none of them always applies |
| `undecided` | Something that may matter is outside the [model](cascade-model.md) |

## An element of a page

```sh
ubis explain --css app.css --property color --html page.html --select "#save" \
  --state hover --state "#menu:checked" --media "width: 800px" --container "width: 400px"
```

- `--html`: a whole page, or one element with everything in it, as the browser has it. Copy it from the
  developer tools, for example. Siblings and children are known then, so `+`, `~`, `:has()`, `:nth-child()`,
  `:empty` and the like can be decided. `<style>` elements in the file are not read.
- `--select`: a selector that matches exactly one element of it.

Browsers repair HTML while they read it; Ubis does not. If they would add or move something, as for a `<tr>`
directly in a `<table>` or a missing end tag, that is an error with its line.

## An element without a page

```sh
ubis explain --css app.css --property opacity --exact \
  --tag button --class btn --class sm --attr type=button \
  --parent "div.toolbar" --parent "main#app" --parent body --parent html \
  --state hover --media "width: 800px" --media "prefers-color-scheme: dark"
```

- `--exact`: the element and its parents have no other classes and attributes than these. Give classes in
  the order of the document, because `[class^="btn"]` depends on it.
- `--parent`: an element around it, the nearest first. Above the last one anything is possible, unless it
  is `html`. States can be added, as in `"div.card:hover"`.

## The situation

`--state`, `--media`, `--container` and `--supports` work with all four ways. Each can be given more than once, and
what you do not mention stays open.

**`--state`** is a pseudo-class that matches, such as `hover` or `checked`, or does not, such as `not-checked`.

- With this option, neither the element nor a parent is hovered, active or focused unless you say so, or it
  follows: whoever is over a button is also over its parents. `--state none` says only that.
- If another element inside a parent has the focus, write `:focus-within` on that parent.
- With `--html`, it can also be said of other elements: `--state "#search:focus"`, `--state "#menu:not(:checked)"`.
- Other states stay open. So does `:hover` with `active`, and `:focus-visible` with `focus`.

**`--media`** takes `width` and `height` in `px`, `em`, `rem` or `in`; `screen` or `print`; or `prefers-color-scheme`,
`prefers-reduced-motion`, `prefers-contrast`, `forced-colors`, `orientation`, `hover`, `pointer`, `scripting`. An `em`
is 16 pixels, as in a browser whose font size was not changed. Conditions that need something else stay open.

**`--container`** describes the container that a query finds:

- Its size: `"width: 400px"`, or `"card width: 400px"` for queries with that name. It is the size of the content.
  Sizes are only compared in one unit, because an `em` is different in every container: for queries in `em`, give
  the size in `em` too.
- A custom property: `"style(--tone: loud)"`, `"card style(--tone)"` or `"not style(--tone: loud)"`. Queries without
  a name ask the parent. With `--html` or `--parent`, what your files set on the elements around is worked out, if
  it is one word or number and certain. Values count as different only if they are single words or numbers and
  no file has an `@property`.
- `none`: there is no container, so no size query applies.

`scroll-state()` stays open.

**`--supports`** says what the browser supports, as written in `@supports`: `"display: grid"`, `"not display: grid"` or
`"selector(:open)"`. `all` is for whatever you do not mention. A browser drops a rule if it does not know a part of
its selector. So `:open` and others that are not in every browser leave the answer open until you say this.

**`--lang`**, with `--css` only, is the language where no `lang` attribute gives one. A server or a `<meta>` can set
it, so without this option it is open there. `""` is none.

## What follows from attributes

Attributes and what is around an element decide more, if they are known, as with `--html` or `--exact`:

| Selector | Decided by |
| --- | --- |
| `:disabled`, `:enabled` | The attribute, a `fieldset` around it, the `optgroup` of an option |
| `:required`, `:optional`, `:read-only`, `:read-write` | Attributes, the type of the field, `contenteditable` around it |
| `:any-link`, `:open` | `href`; `open` of `details` and `dialog` |
| `:checked`, `:valid`, `:in-range`, `:placeholder-shown`, `:link`, `:target` and similar | Ruled out where they are impossible. Otherwise they depend on a person: use `--state` |
| `:lang(en)` | `lang` on the element or around it. Lists, quotes and `*` are not known to every browser |
| `:dir(rtl)` | `dir` on the element or around it. For `auto`, the first letter with a direction, for Latin, Greek, Cyrillic, Hebrew, Arabic, Chinese, Japanese and Korean letters |

Where browsers differ, as for `:optional` on a button, the answer stays open.

## Which stylesheets count

`--css` takes files and directories, in the order in which the page loads them. Stylesheets that an `@import` names
are read too, with the layer, the `supports()` and the media query of the import. Web addresses, addresses that
start with `/`, and files that are missing are not: they are counted in the answer. In a directory, a file that
another one imports is not loaded a second time.

## Limits

- Other stylesheets, inline styles, scripts, animations and inheritance are not considered.
- What a script changes stays open, and so do rules in a file with a default `@namespace` other than HTML.
- Logical and physical names, such as `padding-block` and `padding-left`, are told apart by assuming horizontal
  text, unless the files set `writing-mode`. Whether text runs to the left or the right stays open.
