# Cascade model

What Ubis can decide about CSS, and where it stops. The model is in `crates/cascade`, and every command rests on
it. Everything else is **unknown**, and unknown is never treated as safe or as a proven conflict.

`explain` knows more than two selectors to compare: it is told about one element and its situation. Where that
decides more, it is said here; how to use it is in [`ubis explain`](explain.md).

## Precedence

Follows [css-cascade-6](https://www.w3.org/TR/css-cascade-6/#cascade-sort) for author
styles in one tree: importance, layer, specificity, scoping proximity, order.

- Layers: nested, dotted, anonymous and reopened layers; a layer's own rules after its
  sublayers; reversed for `!important`.
- Unknown layer order: a layer first named inside a conditional rule, or after an `@import`, which
  may have named it before. An `@import` into a layer of its own names only that one. An `@import` that
  comes after other rules is ignored, as in browsers, and so is one after an `@import` and a `@layer a;`
  statement.
- `@scope`: at equal specificity, a scoped rule beats one outside any scope, whatever their order.
  Between two scoped rules the nearer root wins. `explain` knows distances if you give the parents;
  otherwise there is no winner. A scope in a scope has its roots among the elements of the outer one,
  and only the distance to the inner root counts. Declarations directly in it are for the root, with the
  specificity of `:where(:scope)`. In a group there, such as `@media`, some browsers skip them, so that is unknown.

- `&` where a selector around it is for a pseudo-element, as in `p, .a::before { &.b { … } }`. That one matches
  nothing, and browsers count its specificity differently, so it is unknown if it is the highest.
- `style` attributes, in `explain` only: they beat every rule of the same importance, whatever its layer.

Not considered at all: other stylesheets, scripts, user styles, shadow trees, animations and transitions.
Inheritance and custom properties are followed by `explain`, see [the value](explain.md#the-value).

## Selectors: can one element match both?

This asks about every possible element, as the conflict analysis has to.

| Modeled | Treated as unknown |
| --- | --- |
| Type, class, ID, all attribute operators | Namespaces, except `*\|` in `explain` |
| `:is()`, `:where()`, `:not()` | Arguments with combinators inside them, unless otherwise disproved |
| Descendant and child combinators | `+` and `~`, except in `explain` |
| `:hover`, `:active`, `:focus*` as independent states | Satisfiability of any other pseudo-class |
| Contradictions such as `:enabled:disabled` and `:x:not(:x)` | `:has()` and `:nth-*()`, except in `explain`; `:host`, unknown functions |
| Pseudo-elements as separate boxes | Functional and vendor-prefixed ones |

Assumptions: HTML in no-quirks mode, one ID per element. Attribute values that differ only
in case are unknown unless the attribute is `data-*` or `aria-*`, since HTML compares some
of them case-insensitively.

A "yes" comes with an example element. Work per question is bounded; past the bound the
answer is unknown.

## Assumption about modifiers

For compiled recipes only, the analysis of composed recipes assumes that an element has at most
one value per axis. Browsers do not enforce that; `ubis check --markup` checks static markup. The
optimizer does not use the assumption.

## Conditions

`@media`: width and height ranges in one unit, `print`/`screen`, and features with a single
value such as `prefers-color-scheme`. Comma lists, `not`, `or` and mixed units are unknown.
`@supports` and `@container` are compared by text only. `explain` evaluates all three for the window, containers
and browser that you describe.

## Properties: do two declarations write the same value?

Write-sets are generated from browsers by `tools/gen-properties.mjs`, as the union over
Chromium, Firefox and WebKit. That covers resets, such as `border` resetting
`border-image`. Logical against physical (`margin-left`, `margin-inline-start`) is unknown,
as it depends on the writing mode. A property missing from the data is unknown against
everything.

## Validity

Whether browsers know a property, a value or a selector is a separate question with
[data of its own](adr/0009-validity-from-browsers.md). For `explain`, a declaration that
is certainly not valid cannot apply, and one that no tested browser accepts may apply in a newer one. One that only some
of the tested browsers accept stays open, unless `--supports` says what yours does.

## How it is checked

`tests/browser/selectors.test.mjs` generates 6,000 selector pairs per run. In each engine
every example element must match both selectors, no generated element may match a pair
called disjoint, and the predicted winner must be the computed one. This is testing, not
proof.

`tests/browser/explain.test.mjs` generates pages and stylesheets, and checks every answer of `explain` for
elements in their page and with a line of parents only, some of them hovered or focused: winners, properties
that nothing sets, and rules that are said not to apply. It also compares the lists of pseudo-classes. `tests/browser/scope.test.mjs` does so for `@scope`, also with
declarations directly in it.

`tests/browser/states.test.mjs` generates 1,500 documents and compares 38 selectors about states, language and
direction on every element. It also generates 300 sets of files that import each other, and 800 style queries.

`tests/browser/page.test.mjs` generates 6,000 HTML documents. Those that `--html` accepts must become the same
elements, attributes and text in every engine.

`tests/browser/variants.test.mjs` compiles 360 random recipes and compares about 17,000
selections per engine with a small model of what they mean.
