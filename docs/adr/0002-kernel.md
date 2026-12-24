# 2. A small kernel without dependencies

Everything that can justify a rewrite or a "proven" diagnostic is in `crates/cascade`: selector
intersection, specificity, precedence, conditions, property overlap, and the verifier. It uses
only the standard library, does no I/O, and contains no `unsafe`.

This makes the trusted part small enough to review, lets browser tests target it directly, and
keeps open the option of proving `verify` correct in a verified language such as Rattle, which
accepts a dialect of Rust. That would cover the comparison of flattened stylesheets. Parsing and
the CSS argument in the [safety model](../safety-model.md) would still be trusted.
