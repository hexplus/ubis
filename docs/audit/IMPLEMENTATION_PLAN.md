# Plan

The order of work, and why. States are in the [tracker](IMPLEMENTATION_TRACKER.md).

1. **Correctness** (C1 to C5). Wrong answers first: slots, then what browsers skip, then imports. Suppressing findings
   belongs here, because a check that cannot be silenced gets switched off as a whole.
2. **Meaning** (S1 to S3). `check` learns to follow class expressions with the code that `prune` has. It needs a third
   answer besides yes and no, which the kernel has. Then a graph of what uses what. The parts exist as maps in
   `model.rs`, `names.rs` and `ir.rs`; the graph should be built from these and not beside them.
3. **Speed** (F1). Only after the graph, because a cache is only correct if it knows what depends on what. Measure
   first: 4,000 recipes take under a second.
4. **Editors and answers** (D1, D2). References and renaming need the graph.
5. **Surroundings** (E1 to E4). SARIF does not depend on anything and can come at any time.
6. **Proof** (V1, V2).

Two things differ from the order that was asked for:

- Findings that can be suppressed move from the diagnostic system to the first phase, for the reason above.
- Unknown properties are warnings and not errors. The list of what browsers know ages, and an error would break builds
  for CSS that is newer than Ubis. `--strict` makes them fail.

## Targets

- No finding for CSS that a tested browser accepts, on random and on published stylesheets.
- 1,000 recipes: `check` with markup under 0.5 s on the machine of the baseline.
- `analyze` on Bootstrap under 1 s.
