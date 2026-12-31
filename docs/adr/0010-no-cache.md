# 10. Nothing is cached between runs

**Decision:** Each run of the command line reads and checks everything. Within a run, files are read by several threads,
and what was found out about a class with the same other classes is remembered. The language server keeps what it needs
in memory. Nothing is written to a cache on disk.

**Why:** Measured on public projects, a check takes 0.03 to 0.5 seconds, and about 4 seconds for 20,000 files
([measurements](../benchmarks.md#ordinary-projects)). A finding can depend on any file: a class does nothing because of a
stylesheet, a custom property is known because a script names it. A cache would have to know all of that, and its
mistakes would look like clean code.

**Alternatives:**

- *Store the parsed files.* Reading them back takes time too, and there is little to save: with 20,000 files, finding
  styles in components and parsing all CSS takes about 0.4 of the 4 seconds.
- *Store findings by file, with all files they depend on.* This helps in projects many times larger than those tried, and
  needs the graph of names to be complete. It can still be added; the output must then be the same with and without it,
  also after random changes.

**Consequence:** In CI there is nothing to store or restore. In projects of far more than 20,000 files, name the
directories that matter, or use [`--since`](../checking.md#only-what-is-new) to see only new findings; it takes two to three
times as long, as it checks two states.
