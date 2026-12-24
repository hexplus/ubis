# 3. Variant conditions carry no specificity

Variants are emitted as `.button:where(.danger, .tone\:danger)`.

With `.button.danger`, a variant would outrank the base and a compound variant would
outrank both. A recipe composed on top could then only override it with an equally specific
selector, and precedence would depend on how many axes a variant names. With `:where()` everything
in a recipe weighs one class, and position decides.

Defaults are encoded as "none of the other values", so a default never competes with another value
of its axis. For two other values, see [ADR 4](0004-variants-as-classes.md).

Cost: `:where()` and selector lists in `:not()` need browsers from 2021 or later.
