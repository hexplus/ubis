# 9. What is valid is asked of browsers

`tools/gen-validity.mjs` takes every word in the CSS specifications and tries it as a value of every property in
Chromium, Firefox and WebKit, with one sample of each kind of value: a length, a number, a color and so on. The union goes
into a table, `crates/analysis/src/validity_data.rs`, about 134 kB. Ubis reports what is not in it.

**Requirements.** Valid CSS must not be reported, also if it is old, unusual or only works in one browser. That matters more
than noticing every mistake: people switch off a check that is wrong now and then.

**Consequences.**

- A finding rests on evidence: these versions of these browsers drop it.
- The table ages. Findings are therefore warnings marked "(possible)", unless the grammar alone settles them, and the table
  has to be generated again for new browsers.
- The table knows single words and values. How they go together is in a second table, `grammar_data.rs`, about 70 kB:
  the grammars of the specifications, as [css-tree](https://github.com/csstree/csstree) and webref give them.
  `tools/gen-grammar.mjs` tries each grammar with about 6,000 values in the browsers. If one of them accepts something that
  the grammar refuses, the grammar is corrected by hand in that script, or left out. 449 properties have one, and 33 were
  left out.

`tests/browser/validity.test.mjs` compares about 72,000 declarations with every engine: random ones, and ones that
follow the grammar of the specifications. None that a browser accepts may be reported. Of the wrong ones, about 63%
are reported; many of the others are prefixed or not judged on purpose. [Evaluation](../evaluation.md) measures
mistakes in real CSS.

The same script notes which of the three lacks what the others have, for [projects that name their
browsers](../diagnostics.md#browsers-of-a-project-ub0015). There, a wrong "no" would be a wrong report, and the WebKit of
Playwright lacks things that Safari has. So the data of MDN, [@mdn/browser-compat-data](https://github.com/mdn/browser-compat-data),
can take a finding away, and never adds one.

Considered:

- *[Lightning CSS](https://lightningcss.dev/).* It keeps values it cannot parse without saying whether they are wrong or
  only new to it, and brings a second parser with its own idea of where a broken rule ends.
- *Only the grammars of the specifications*, as css-tree uses them. They leave out what browsers accept for compatibility
  and do not always agree with them: in the evaluation, this reports CSS that works.
- *Errors instead of warnings.* A build would then fail for a property that is newer than the table.

The words come from [@webref/css](https://github.com/w3c/webref) and css-tree, both under the MIT license, and the data of MDN is
in the public domain (CC0). They are development dependencies of the browser tests, and not part of Ubis.
