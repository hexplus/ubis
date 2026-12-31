# Risks

| Risk | Class | Now | What remains |
| --- | --- | --- | --- |
| Valid CSS is reported as wrong | P0 | Asked of three browsers; about 72,000 declarations per run, and published CSS of 53 packages without a [false report](../evaluation.md) | The table ages with every browser release. Findings are "possible" warnings, and can be ignored |
| Ubis says "safe" where it does not know | P0 | Three-valued answers, compared with browsers on random pages | Everything in [the model's limits](../cascade-model.md) |
| Findings in projects that never chose the rules of Ubis | P0 | Only what browsers discard, what repeats, and what has no effect. Tried on public projects | Which findings people want is not known |
| A rewrite changes a page | P0 | Separate verifier, random tests | Scripts that edit rules; [not covered](../safety-model.md) |
| `prune` leaves out what is used | P0 | Random scripts and projects | Not tried on a real project |
| Hostile or broken input | P1 | No unsafe code; limits for nesting, files, comparisons; fuzzing | Fuzzing is random and not guided by coverage. Memory is not limited beyond 32 MiB per file |
| `analyze`, `explain` and `externalCss` read files that an `@import` names, also outside the project | P1 | Only local files; web addresses are never loaded | Only `.css` files are read. A stylesheet from someone else can make Ubis read one that the user can read, and a finding shows the line. The compiler itself stays inside the project |
| Known vulnerabilities in dependencies | P1 | Three direct ones, versions locked | `cargo audit` is not part of CI |
| Slots in deep nests in older browsers | P2 | They get no variant instead of a wrong one | [ADR 5](../adr/0005-slot-variants.md) |
| Larger output for variants with slots | P2 | 1.8 times in the worst case, see [the tracker](IMPLEMENTATION_TRACKER.md) | |
| macOS is not confirmed | P2 | Its last CI job was cancelled | Run it again |
| Nobody but its author has used Ubis | P1 | | Whether the findings help is not known |
