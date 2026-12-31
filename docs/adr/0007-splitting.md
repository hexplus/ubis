# 7. Recipes are split where order cannot matter

Bundlers load stylesheets in whatever order routes are visited. Between rules of equal specificity,
the last one wins, and Ubis relies on that ([ADR 3](0003-zero-specificity-conditions.md)). So splitting
must not separate two rules whose order can decide something.

The analysis already answers that question for two declarations. Recipes are joined into one file if one
composes the other, or if a rule whose subject is not an element of its own recipe can meet a rule of
the other with equal weight. Rules for a recipe's own elements only meet another recipe's where markup
puts both classes on one element. That is a matter for the markup check (UB4007), because joining for
that possibility would join everything.

A layer is required, because it settles the order against tokens, themes and other CSS.

Considered:

- *A sublayer for each recipe, in a fixed order.* Exact for every element, but layers rank above
  specificity. `&:disabled` in one recipe would lose to a plain rule of a later one, so a split project
  would look different from one that is not.
- *One file for each recipe that imports what it composes.* A stylesheet imported twice is applied where
  it is imported last, which changes the order.
- *Leaving it to the bundler.* It does not know which order matters.

A browser test loads the files of random projects in several orders and compares every element with the
single file.
