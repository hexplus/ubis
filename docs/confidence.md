# What the answers mean

Ubis reads the source and not the page, so some questions have no answer there. It says which ones. Three things can be
true of a statement:

| | Meaning | Where you see it |
| --- | --- | --- |
| **Proven** | It follows from the CSS that Ubis read, by its [model of the cascade](cascade-model.md) or by the grammar | A finding without a mark; "same" from `verify`; `wins` from `explain`; a safe correction |
| **Possible** | It is right unless something that Ubis cannot see says otherwise | A finding marked "(possible)"; "wins when it applies"; a suggested correction |
| **Unknown** | It cannot be decided | "not proven" and "not decided" from `verify`; `undecided` from `explain`; "need a look" from `rename` |

Unknown never becomes "safe", and never becomes a certain finding.

## How sure is not how bad

Severity and confidence are separate. Severity says what to do about a finding: an error stops a build, a warning does so with
`--strict`, a note never does. Confidence says how much it rests on. Both are in `--format json`, as `severity` and
`confidence`, which is `proven` or `possible`.

- `rgb(hello)` is a proven warning: no grammar has it, but the page still works.
- `backgroud: red` is a possible warning: no tested browser knows it, and one could in ten years.

## What makes something only possible

- **A newer browser.** What browsers accept was asked of one version of each.
- **A stylesheet that Ubis did not read**, from a package, a server or a script.
- **A script** that adds a class or a style.
- **A state or the size of the window**, unless you name it for `explain`.
- **Browsers that disagree.** In `@media ((color) adn (hover))`, Safari ignores what follows `(color)`, and other browsers
  skip all of it.

Everything is said about the files that Ubis read. `ubis check` ends with what it did not read, and `ubis doctor` lists it.

## What is unknown without saying so

`ubis check` reports what it finds. It does not list what it could not judge, such as a class that is put together at
runtime, or a wrong value that it did not notice. No findings means that none were found, not that there are none.
[Evaluation](evaluation.md) says how much is found, and [status](status.md#known-limits) what is not.

## How this is checked

Random pages, stylesheets, selectors, values and changes are compared with Chromium, Firefox and WebKit on every run of the
tests. A statement that one of them contradicts fails the test. That is evidence and no proof: "proven" means proven in the
model, and the tests look for places where the model is wrong. The [safety model](safety-model.md) gives the argument for
corrections that are made without asking.
