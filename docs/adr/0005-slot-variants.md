# 5. Variants reach slots through descendant selectors and a style query

With `C` for a card on which the variant's condition holds and `N` for one on which it does not, a
slot inside a variant becomes

```css
.card { --ubis-card-1: 0; }
.card:where(C) { --ubis-card-1: 1; }
.card__header:where(C *:not(C N *), C N C *:not(C N C N *)) { ... }
@container style(--ubis-card-1: 1) {
  .card__header { ... }
}
```

The first of the two rules for the header needs no new browser: it means inside a matching card with no other card
in between, or inside a matching card that is nested twice. Around the elements it leaves out, matching cards and
others alternate at least four times. For these, the custom property says what the nearest card is: it is
inherited, and every card sets it. The second rule applies to the others too, where it repeats the first.

**Requirements.** The slot must follow the nearest card, at any depth. The rule must weigh as much as any other
rule of a recipe, one class, because composition and overriding rest on source order
([ADR 3](0003-zero-specificity-conditions.md)).

**Cost.** Each variant with a slot is written twice, and its card has two more declarations. Chrome 111,
Safari 18 and Firefox 151 have style queries; Firefox got them in May 2026. An older browser skips the second rule, so in
a deep nest the slot has no variant, which is not right either, but never the variant of another card. A browser test
compares nested trees of up to nine levels with a model.

A card in a shadow tree counts for the elements that are slotted into it, since custom properties are inherited that
way, but only if the stylesheet is loaded there. This was not tested.

Considered:

- *`@scope (C) to (.card)`.* Exact at any depth. But scoping proximity ranks above source order, so a
  slot variant would beat a later rule of equal specificity, which nothing else in a recipe does.
- *Only the style query.* Shorter, but slots of variants would do nothing at all in browsers without it, also in the
  usual case of a single card.
- *More levels in the selector.* No finite selector covers every depth, and each level makes all of them longer.
- *Values in custom properties, set by the variant and read by the slot.* This needs a name for every property,
  and a slot cannot go back to "not set" without changing what the element would have had.
- *A modifier on the slot itself.* Every slot would have to repeat the card's modifiers, in markup
  and at runtime.
