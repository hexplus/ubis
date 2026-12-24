# 9. What is valid is asked of browsers

`tools/gen-validity.mjs` takes every word in the CSS specifications and tries it as a value of every property in
Chromium, Firefox and WebKit, with one sample of each kind of value: a length, a number, a color and so on. The union goes
into a table, `crates/analysis/src/validity_data.rs`, about 90 kB. Ubis reports what is not in it.

**Requirements.** Valid CSS must not be reported, also if it is old, unusual or only works in one browser. That matters more
than noticing every mistake: people switch off a check that is wrong now and then.

**Consequences.**

- A finding rests on evidence: these versions of these browsers drop it.
- The table ages. Findings are therefore warnings marked "(possible)", unless the grammar alone settles them, and the table
  has to be generated again for new browsers.
- For a value with several parts, the table has no grammar. Only words that no property takes, numbers without a
  unit in lists of lengths, unknown units and functions, and broken colors are noticed there.

`tests/browser/validity.test.mjs` compares about 72,000 declarations with every engine: random ones, and ones that
follow the grammar of the specifications. None that a browser accepts may be reported. Of the wrong ones, about 41%
are reported.

Considered:

- *[Lightning CSS](https://lightningcss.dev/).* It keeps values it cannot parse without saying whether they are wrong or
  only new to it, and brings a second parser with its own idea of where a broken rule ends.
- *Matching the grammars of the specifications*, as [css-tree](https://github.com/csstree/csstree) does. It would notice
  more in values with several parts. The grammars leave out what browsers accept for compatibility and do
  not always agree with them. This can still be added on top, for properties where a test shows that both agree.
- *Errors instead of warnings.* A build would then fail for a property that is newer than the table.

The words come from [@webref/css](https://github.com/w3c/webref) and css-tree, both under the MIT license. They are development
dependencies of the browser tests, and not part of Ubis.
