# 4. Variants are classes

An element is written `class="button danger"`, not `class="ubis-button" data-ubis-tone="danger"`.

Reason: much less to write, and class strings are what every framework already handles.

What attributes would give for free, and what takes its place:

- *One value per axis.* An attribute holds one value; a class list can hold several. So one value is
  a contract that the analysis assumes and `ubis check --markup` checks. The optimizer
  does not rely on it.
- *Axis names.* `danger` does not say which axis it belongs to. Within a recipe that is resolved
  at compile time; where it cannot be, only `axis:value` is generated, rather than choosing.
- *Private names.* `.danger` in someone else's CSS matches too. The qualified form and the
  namespace avoid it.

Considered: emitting `.button.danger`. It is shorter, but brings back the specificity problems in
[ADR 3](0003-zero-specificity-conditions.md).
