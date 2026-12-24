# 5. Variants reach slots through descendant selectors

With `C` for a card on which the variant's condition holds and `N` for one on which it does not, a
slot inside a variant becomes

```css
.card__header:where(C *:not(C N *), C N C *) { ... }
```

that is: inside a matching card with no other card in between, or inside a matching card that is
nested twice.

**Requirements.** The slot must follow the nearest card. The rule must weigh as much as any other
rule of a recipe, one class, because composition and overriding rest on source order
([ADR 3](0003-zero-specificity-conditions.md)).

**Cost.** Exact for up to three alternating levels. In compact, cozy, compact, cozy, the innermost
header wrongly gets the compact style. No finite selector of this kind covers every depth; each
further level would make every such selector longer for a case nobody has shown us. A browser test
compares nested trees of up to three levels with a model.

Considered:

- *`@scope (C) to (.card)`.* Exact at any depth. But scoping proximity ranks above source order, so a
  slot variant would beat a later rule of equal specificity, which nothing else in a recipe does.
- *Custom properties set by the variant and read by the slot.* Inherited, so the nearest card wins
  without any selector. But it needs a name for every property, and a slot cannot go back to "not
  set" without changing what the element would have had.
- *A modifier on the slot itself.* Every slot would have to repeat the card's modifiers, in markup
  and at runtime.
