# Safety model for `optimize`

## Contract

For every document and environment, the output gives every rendered box the same cascaded
values as the input, in any browser, whatever other stylesheets exist, **provided** nothing
observes the stylesheet itself. Not covered:

- Scripts that read or edit rules through CSSOM, or depend on rule counts or positions.
- Source maps of the input file, which are not updated.
- Devtools output.

Do not optimize stylesheets whose rules are edited by scripts.

[`ubis fix`](corrections.md) uses OPT001 and the same verifier. [`ubis verify`](verifying.md) compares any two
stylesheets, and knows more ways in which they can be the same.

## Rewrites

| ID | Rewrite | Condition |
| --- | --- | --- |
| OPT001 | Remove a declaration | An identical one (name, value, importance) follows, for the same selector list text, in the same block; no comment inside |
| OPT002 | Remove a rule without declarations | No comment inside; if it was empty to begin with, no pseudo-element in the selector; no `@import`, `@namespace` or `@charset` later in the file |
| OPT003 | Join two rules | Direct neighbours with the same selector list text and no comment between |

**Why OPT001 is safe.** Both declarations have the same origin, layer, scope and
specificity, match the same elements in the same conditions, and are valid in the same
browsers. Whenever the first applies the second does too, and wins by order. So the first is
never the winner, and removing it changes nothing. This holds without knowing what the
selector, value or condition means.

**Why OPT003 is safe.** The sequence of declarations with their selectors does not change.

**OPT002's exception** was found by testing: in Firefox, an empty `.a::before {}` changes what
`getComputedStyle(el, "::before")` returns.

**A rule can matter without declarations.** Browsers ignore `@import` and `@namespace` after a
style rule, even an empty one, and `@charset` anywhere but at the first byte. Removing the rule
would bring an ignored one to life. So such rules stay, and the verifier compares the selectors
that precede each of these at-rules.

Not attempted: two different values for one property (the first may be a fallback), nested
rules, `@scope`, `@keyframes`, `@font-face`, and joining rules with equal declarations but
different selectors (one invalid selector would disable both).

## Verification

The optimizer edits text. Then, independently:

1. The output is parsed from scratch, and both files are flattened to declarations plus
   everything else verbatim.
2. `ubis_cascade::verify` accepts only if the output is the input minus declarations that
   have a later identical twin in the output, and the same selectors precede every `@import`,
   `@namespace` and `@charset`.
3. If it objects, the input is returned and the command fails.

A file with a block, string or comment that is never closed is not touched at all, because it is unclear
what belongs to it. The command says so, with the line.

The records in `--format json` are explanations, not proofs. Trusted parts are the parser,
the flattening, and the argument above. The parser matters most for broken CSS: it has to end each
malformed rule where browsers do, or removing its neighbour could change what they swallow. The verifier is small and has no dependencies so
that it could be formally verified later; see [ADR 2](adr/0002-kernel.md).

## Evidence

`tests/browser/optimizer.test.mjs` compares computed styles before and after for 400 random
stylesheets and a hand-written fixture, in three engines. It loads pages with ignored `@import`
and `@namespace` rules, and confirms that a deliberately wrong rewrite is noticed. A second
corpus, about 1,400 rewritten sheets per run, is broken at random first.

`crates/cli/tests/fuzz.rs` feeds broken input to everything: no panics, output that is valid CSS,
and no rewrite that the verifier refuses.
