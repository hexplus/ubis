# Diagnostics

Codes are stable and never reused. They have three severities:

- **Errors** fail the command, with exit code 1.
- **Warnings** fail it only with `--strict`.
- **Notes** (`info`) never do.

A finding marked "(possible)" depends on something outside the [model](cascade-model.md), such as a stylesheet
that Ubis did not read. The others are certain. `ubis check` reports all of them in a [project](checking.md);
`ubis analyze` reports UB0xxx and UB3xxx in CSS files. [Editors](editors.md) show what is wrong in `.ubis.css` files
and in the markup that uses them.

`--format json` prints a list of `diagnostics`, each with `code`, `severity`, `confidence`, `message`, `locations`,
`notes`, `help` and `fix`, the edits of a [correction](corrections.md) if there is one. A mistake that is repeated is one
finding: the text shows three places, and JSON all of them. `--format sarif` prints SARIF 2.1.0, which GitHub and other
services show next to the code:

```sh
ubis check --format sarif > ubis.sarif
```

## Ignoring findings

A comment with the code, and the reason after a colon, turns off a finding at one place:

```css
.card {
  /* ubis-ignore UB0004: for the preview browser of the kiosk */
  colr: red;
}
```

It counts for the line it is on if something is before it. Otherwise it counts for what follows: a declaration, a
selector, or in markup a whole start tag. The same mistake at another place is still reported. Name several codes with
spaces between them. `ubis-ignore-file` counts for the whole file. In markup and scripts, write it as `<!-- ... -->`,
`// ...` or `/* ... */`.

A comment that ignores nothing is a finding itself, so that old ones do not stay. The last line of the output says how
many findings were ignored.

For a whole project, `severity` in `ubis.config.json` sets `off`, `info`, `warning` or `error` for a code. `analyze`
reads this setting too:

```json
{ "input": ["styles"], "severity": { "UB3002": "off", "UB0010": "warning" } }
```

UB0010 is off unless it is set here. It asks for a reason in every comment.

What stops the compiler cannot be ignored: these are the errors in `.ubis.css` files, for which there is no output.

## All codes

| Code | Severity | Meaning |
| --- | --- | --- |
| UB0001 | warning | Browsers discard this syntax (error in `.ubis.css`) |
| UB0002 | warning | A block, string, comment or `url()` is never closed (error in `.ubis.css`) |
| UB0003 | error | Nested too deeply to analyze |
| UB0004 | warning / info | [No tested browser](#names-and-values-ub0004-to-ub0008) knows this property. A note if a specification has it |
| UB0005 | warning | No tested browser accepts this value |
| UB0006 | warning | A number with a unit that CSS does not have |
| UB0007 | warning / info | Browsers drop the rule because of its selector: broken, or with an unknown pseudo-class or pseudo-element. A note if a specification has it |
| UB0008 | warning | Unknown at-rule |
| UB0009 | warning | A comment that [ignores findings](#ignoring-findings) and has no effect |
| UB0010 | off | A comment that ignores findings without a reason |
| UB0011 | warning / info | [Condition](#conditions-and-at-rules-ub0011-to-ub0014) of `@media`, `@container` or `@supports` that browsers do not understand. A note if a specification has it |
| UB0012 | warning | Keyframe, or declaration in it, that browsers skip |
| UB0013 | warning | At-rule that browsers ignore at this place, or with this name |
| UB0014 | warning | `@property` that browsers skip, because something in it is missing or wrong |
| UB0015 | off | Something that [one of your browsers](#browsers-of-a-project-ub0015) does not have |
| UB1101 | error | Malformed or misplaced directive |
| UB1102 | error | Unknown axis, value or slot |
| UB1103 | error | Defined twice |
| UB1104 | warning | An axis value other than the default has no `@variant` |
| UB1105 | error | Selector is invalid or cannot be used in a recipe |
| UB1106 | error | Default is not one of the values |
| UB1107 | error | Unknown recipe in `@compose` |
| UB1108 | error | Not supported here |
| UB1109 | info | A short modifier is ambiguous in its recipe; only `axis:value` works |
| UB1110 | error | One class would select two recipes, because of the names for [legacy attributes](language.md#legacy-attributes) |
| UB1111 | error | An imported `.ubis.css` file was not read |
| UB1112 | error | Imports lead back to the same file |
| UB1201 | warning | Undefined token without a fallback. Reported once for each name, with the other places it is used |
| UB1202 | error | Tokens refer to each other in a cycle |
| UB1203 | error | A theme sets something that is not a token |
| UB1204 | warning | A theme changes a token's kind, such as length to color |
| UB1205 | error | Token defined twice |
| UB1207 | error | A token's value is not of its declared type |
| UB1208 | warning | A token is used where its type cannot be, such as a color in `padding` |
| UB1301 | error | Recipes compose each other |
| UB1302 | error | `@compose` lists require contradictory orders |
| UB1303 | warning | Composed recipes disagree about a shared axis |
| UB1304 | info | Composed recipes give a short modifier different meanings |
| UB1401 | error | With `split`, something would make the order of files matter |
| UB2102 | warning | Composed recipes compete for a property and nothing says which should win |
| UB2103 | warning | `@override` for something that does not compete |
| UB3001 | warning | Declaration repeated later for the same selector |
| UB3002 | info | Set again later for the same selector, with another value |
| UB3003 | warning | Selector that can never match |
| UB3004 | info | Custom property not defined in the analyzed files |
| UB3005 | warning | An `@import` that browsers ignore, for example because it comes after other rules |
| UB3006 | info | Animation whose `@keyframes` is not in the analyzed files |
| UB4001 | error / info | Two values of one axis on an element. A note if it takes two separate conditions |
| UB4002 | warning / info | `axis:value` where the axis has no such value, or a class that resembles a modifier. The second is a warning if `externalCss` is set, otherwise a note |
| UB4003 | warning | Modifier that is ambiguous here, or has no effect |
| UB4004 | warning | Recipes on one element that no `@compose` combines |
| UB4005 | warning | A class of a composed recipe is missing |
| UB4006 | warning | Legacy attribute that has no effect |
| UB4007 | warning | With `split`, one element has classes from two files that set the same property |
| UB5001 | warning / info | A class that [does nothing on an element](#classes-without-effect-ub5001). A note if more than the order in the stylesheet decides |
| UB5002 | warning | A name that a [CSS Module](#css-modules-ub5002) does not have |

Ordinary overrides, such as base and hover, are not reported.

## Names and values (UB0004 to UB0008)

`ubis analyze` checks these in any CSS, and `ubis check` in `.ubis.css` files:

```text
$ ubis analyze app.css
warning[UB0004] (possible): no tested browser knows the property `backgroud-color`
  --> app.css:2:3  backgroud-color: red;
  help: did you mean `background-color`?

warning[UB0005] (possible): no tested browser accepts `4` for `padding`
  --> app.css:6:12  padding: 4;
  note: browsers skip this declaration
  help: a length needs a unit: `4px`
```

What each property takes was asked of Chromium, Firefox and WebKit; see [ADR 9](adr/0009-validity-from-browsers.md).
A finding means that none of them accepts it. It is a warning and not an error, and mostly "(possible)", because a
newer browser may accept more. What follows from the grammar alone, such as `rgb(hello)`, is certain.

Left alone are

- names and values with a vendor prefix, custom properties and tokens;
- values with `var()`, `env()`, `attr()`, `if()` or a function of your own, `--name()`;
- hacks for old browsers: `\9`, `alpha()`, `progid:`;
- what a condition around it asks for: `made-up` in `@supports (made-up: 1) { ... }`;
- `@font-face`, `@page` and other at-rules with descriptors of their own.

In a value with several parts, a finding names the first part that does not fit: `center` in `border: 1px center red`. Not
every wrong value is noticed. Whether a number is in range is mostly not checked, nor if a `calc()` gives a length or a
number. That a property works in only one of the browsers is not reported. [Evaluation](evaluation.md) says how many
mistakes are found.

A mistake that is made in many places is reported once, with the first three.

## Conditions and at-rules (UB0011 to UB0014)

A browser that does not understand a condition skips what is in it, and nobody is told:

```text
$ ubis analyze app.css
warning[UB0011]: no tested browser accepts `768` for `min-width`
  --> app.css:1:20  @media (min-width: 768) {
  note: this part is never true, and neither is its opposite
  help: a length needs a unit: `768px`

warning[UB0011]: `var(--md)` cannot be in a media query
  --> app.css:4:20  @media (min-width: var(--md)) {
  note: this part is never true, and neither is its opposite
  help: custom properties belong to elements, and a media query to none; write the value itself
```

The same holds for `screen and(hover)`, `max-width: 100px` without parentheses, `and` next to `or`, and features
that do not exist. What `@media` and `@container` can ask, and with which values, was asked of the three browsers too.
Left alone are custom media (`(--narrow)`), features with a prefix, functions such as `calc()`, and conditions that
another tool fills in.

- **Keyframes** (UB0012) need `from`, `to` or a percentage from 0% to 100%. `!important` cannot be in them.
- **At-rules in the wrong place** (UB0013), such as `@font-face` or `@keyframes` inside of a style rule, do nothing.
  Neither do layers and keyframes with a name that cannot be one.
- **`@property`** (UB0014) counts only if all of it is right: `syntax` as a string, `inherits`, and an `initial-value`
  unless the syntax is `"*"`. Whether the initial value fits the syntax is not checked.

## Browsers of a project (UB0015)

Ubis reports what no tested browser accepts. What only some of them have is no mistake, so it is only reported if you
name browsers, in `ubis.config.json` or with `--browsers`:

```json
{ "browsers": ["chromium", "firefox", "webkit"] }
```

```text
$ ubis check . --browsers chromium,firefox,webkit
warning[UB0015] (possible): Firefox 162 does not accept `width: stretch`
  --> src/app.css:1:16  .menu { width: stretch; }
  note: other versions may differ
  help: write another value before it for the others, or put it in an `@supports` that asks for it
```

`chromium` stands for Chrome, Edge and others that are made of it, and `webkit` for Safari. The answers are from one
version of each, which the message names. **Older versions are not known**, and neither are other browsers.

The WebKit that was asked is the one of Playwright on Windows, which is not Safari: it says that it has no
`overscroll-behavior`, for example. The one for Linux has things that no Safari has yet. So Ubis also looks at the
[data of MDN](https://github.com/mdn/browser-compat-data), and is silent if that says that the browser has it. For
WebKit it is also silent if MDN says nothing.

It looks at properties, words, functions and units in values, pseudo-classes and pseudo-elements, features of media
queries, and at-rules. It says nothing about

- whatever is in an `@supports` that names it;
- a declaration with another one of the same property in its rule, that the browser does take;
- names with a prefix such as `-webkit-`, which are for one browser on purpose;
- a query in a list of several, and selectors in `:is()` and `:where()`;
- two words that a browser takes alone and not together.

This is for ordinary CSS and styles in components, not for recipes in `.ubis.css` files.

## Classes without effect (UB5001)

`ubis check .` compares the classes of each element with the stylesheets of the project:

```text
warning[UB5001] (possible): `p-4` does nothing here: `p-8` sets the same and wins
  --> src/index.html:2:17  <p class="p-8 p-4">Hello</p>
```

To override something is how CSS works, and is not reported. This is only for a class of which nothing at all is
left: each of its declarations loses to one of another class that is on the element whenever the first one is. So
`btn btn-primary`, `p-4 md:p-8` and `p-4 hover:p-8` are fine.

It is a warning if the order in the stylesheet decides, because people often take the order in the markup for it. If
the other class wins by its specificity, its layer or `!important`, somebody probably wanted that, and it is a note.

Each stylesheet is judged alone, because Ubis does not know which ones a page loads together. A class is left alone if

- it has a part in a longer selector, such as `.card .title` or `.tab:not(.active)`, or `[class^="icon-"]` finds it;
- it or the other class hides something, as `display: none` does, or appears next to `classList` and the like in a
  script: a moment later it may matter;
- a function such as `twMerge` or `cn` joins the classes, or the element is a component;
- a template language decides which classes are there;
- some tested browser does not accept the value or the selector that would win, such as `width: stretch`. Only words,
  functions and units are compared for this, not each combination of them.

## CSS Modules (UB5002)

`ubis check .` compares the names that scripts take from a `.module.css` file with those that it has:

```text
warning[UB5002] (possible): `styles.titel`: `src/card.module.css` has no class `titel`
  --> src/Card.jsx:3:49  export const Card = () => <h2 className={styles.titel}>Hello</h2>;
  --> src/card.module.css:1:2  .title { font-size: 2rem }  (this one is there)
  help: did you mean `title`?
```

It follows `import styles from`, `import * as styles from` and `import { title } from`, with a relative address or a short
name for a directory if only one file ends like that. It reads `styles.title`, `styles?.title` and `styles["title"]`, and
`composes` in stylesheets.

A name counts as there if it is a class, an ID, an animation, a `@value` or in `:export`. What is only in `:global(…)` is
not exported. Nothing is said

- about a file with `@import`, or with a mixin or loop of another tool, because there may be more classes than written;
- if the name fits in another spelling, such as `cardTitle` for `.card-title`, which tools can be told to allow;
- about `styles[name]`, `const { title } = styles`, `$style` in Vue, and `.module.scss`.

## Markup (UB4001 to UB4007)

`ubis check --markup PATH...` reads class strings in HTML, JSX, TSX, JS, TS, Vue, Svelte and
Astro files. It scans text and does not run or type-check anything:

- Only elements with a recipe's class are judged. Unknown classes are reported only when they
  use `axis:` or are a near miss of a modifier. A near miss may be a class from a stylesheet
  that was not read, such as `ranger` next to `danger`, so by default it is only a note and
  passes `--strict`. Classes of three letters or fewer, and classes defined by the compiled CSS
  or by a `<style>` element in the markup, are not mentioned.
- `externalCss` in the configuration, or `--external-css PATH...`, lists every other stylesheet
  in use, as files or directories. Classes in them are accepted, and a near miss found in none of
  them is a warning. An empty list, `[]`, says there are no others. Local files that they import are read
  too. For a class without a stylesheet you can list, such as one from a
  remote file or a script hook, list a small file containing `.name {}`.
- Expressions are read as far as their classes are written out: `a ? "b" : "c"`, `a && "b"`, templates, lists,
  objects, and calls of `clsx`, `classnames`, `cx`, `cn` and `twMerge`. Classes that exclude each other, as the two
  sides of `a ? "b" : "c"`, are not a mistake. For what is certain under a condition, the finding names the condition.
- Variables are not followed. An element that has one in its class may have more classes than are seen.
- Class names assembled elsewhere, for example in a constant, are not seen.

## The count of `analyze`

`analyze` also counts rule pairs whose winner depends on source order alone. It is large
for any real stylesheet (80,646 for Bootstrap) because it assumes any two classes may meet
on an element. Compare it over time; do not treat it as a list of problems.
