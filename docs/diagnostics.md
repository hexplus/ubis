# Diagnostics

Codes are stable and never reused. They have three severities:

- **Errors** fail the command, with exit code 1.
- **Warnings** fail it only with `--strict`.
- **Notes** (`info`) never do.

A finding marked "(possible)" depends on something outside the [model](cascade-model.md), such as a stylesheet
that Ubis did not read. The others are certain. UB3xxx come from `ubis analyze`; [editors](editors.md) show the
others while you type.

`--format json` prints a list of `diagnostics`, each with `code`, `severity`, `confidence`, `message`, `locations`,
`notes` and `help`.

## All codes

| Code | Severity | Meaning |
| --- | --- | --- |
| UB0001 | warning | Browsers discard this syntax (error in `.ubis.css`) |
| UB0002 | warning | A block, string, comment or `url()` is never closed (error in `.ubis.css`) |
| UB0003 | error | Nested too deeply to analyze |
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
| UB4001 | error | Two values of one axis on an element |
| UB4002 | warning / info | `axis:value` where the axis has no such value, or a class that resembles a modifier. The second is a warning if `externalCss` is set, otherwise a note |
| UB4003 | warning | Modifier that is ambiguous here, or has no effect |
| UB4004 | warning | Recipes on one element that no `@compose` combines |
| UB4005 | warning | A class of a composed recipe is missing |
| UB4006 | warning | Legacy attribute that has no effect |
| UB4007 | warning | With `split`, one element has classes from two files that set the same property |

Ordinary overrides, such as base and hover, are not reported.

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
  them is a warning. An empty list, `[]`, says there are no others. `@import` is not followed here, so
  list imported files too. For a class without a stylesheet you can list, such as one from a
  remote file or a script hook, list a small file containing `.name {}`.
- Class strings with dynamic parts are not judged. Use the typed `classes()` helper there.
- Class names assembled elsewhere, for example in a constant, are not seen.

## The count of `analyze`

`analyze` also counts rule pairs whose winner depends on source order alone. It is large
for any real stylesheet (80,646 for Bootstrap) because it assumes any two classes may meet
on an element. Compare it over time; do not treat it as a list of problems.
