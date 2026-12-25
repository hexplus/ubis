# `ubis explain`

Says which declaration wins for one property of one element, and why. It reads the source, so nothing has to be
rendered. "Wins" always means "among the files given". The [playground](https://hexplus.github.io/ubis/) answers the
same question for code that you paste.

```text
$ ubis explain --html page.html --select "#save" --property background-color
wins                  background: var(--accent, teal)
    .btn  (0,1,0)
    css/app.css:2
value: `navy`
  `--accent` is `navy`, inherited from `main`, page.html:8
scripts, animations and other stylesheets are not considered
```

There are four ways to say which element is meant:

| | Use it for | Leaves open |
| --- | --- | --- |
| `--html page.html --select "#save"` | Any page, with its own stylesheets | The least |
| `--css app.css --class btn` | Any CSS, quickly | Everything you do not mention |
| `--css app.css --exact --class btn --parent "div.card"` | Any CSS, with the element described in full | Siblings and children |
| `--recipe button --variant tone=danger` | A component written in `.ubis.css`; `--slot header` for a part of it | What is around it |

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

## The value

If the winner refers to custom properties, or the value comes from an element further out, the answer says what it is
in the end:

```text
$ ubis explain --html page.html --select b --property color
value: `#222`, inherited from `body`, css/base.css:5
  `--text` is `#222`, inherited from `html`, css/base.css:2
```

It is the value as somebody wrote it, with every `var()` replaced: `2em` stays `2em`, and is relative to the element
that it is inherited from. In JSON it is `value`:

| `kind` | Meaning |
| --- | --- |
| `set` | A declaration for this element sets it to `text` |
| `inherited` | It is that of the element in `from` |
| `initial` | The initial value of the property: somebody wrote `initial`, or a custom property is missing |
| `default` | Nothing sets it, so the browser's default for the element in `default` counts |
| `open` | It cannot be said; `open` has the reason |

If `checked` is `false`, the value was put together from several parts, and Ubis does not know if browsers take it.
If they do not, the declaration counts as `unset`.

Nothing is said where the browser's own styles may matter, as for the color of a button that no rule sets, nor where
a file has an `@property`. This is not worked out for recipes.

## An element of a page

```sh
ubis explain --property color --html page.html --select "#save" \
  --state hover --state "#menu:checked" --media "width: 800px" --container "width: 400px"
```

- `--html`: a whole page, or one element with everything in it, as the browser has it. Copy it from the
  developer tools, for example. Siblings and children are known then, so `+`, `~`, `:has()`, `:nth-child()`,
  `:empty` and the like can be decided.
- `--select`: a selector that matches exactly one element of it.
- Its stylesheets are read in order: each `<link>` with its `media`, and each `<style>`. Addresses that start with `/`
  are looked for next to the page, in the current directory, and in `public`, `static` and `dist` there. Web addresses
  are not loaded, and the answer counts them.
- With `--css`, only the files that you name count, and no `<link>` or `<style>`.
- `style` attributes always count.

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
its selector. So `:open` and others that are not in every browser leave the answer open until you say this. The same
holds for values such as `width: stretch`.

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

`--css` is for a page that is built somewhere else, or for no page at all. It takes files and directories, in the order in which the page loads them. Stylesheets that an `@import` names
are read too, with the layer, the `supports()` and the media query of the import. Web addresses, addresses that
start with `/`, and files that are missing are not: they are counted in the answer. In a directory, a file that
another one imports is not loaded a second time.

## Limits

- Other stylesheets, scripts and animations are not considered.
- What a script changes stays open, and so do rules in a file with a default `@namespace` other than HTML.
- Logical and physical names, such as `padding-block` and `padding-left`, are told apart by assuming horizontal
  text, unless the files set `writing-mode`. Whether text runs to the left or the right stays open.
