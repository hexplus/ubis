// Two stylesheets that `ubis verify` calls the same must give every element
// the same styles.
import assert from "node:assert/strict";
import { test } from "node:test";
import { engines, oracle, random, seed } from "./support.mjs";

const PAIRS = 3000;
const r = random(seed + 21);
const values = {
  color: ["red", "blue", "var(--v)", "not-a-color", "inherit"],
  margin: ["0", "3px", "revert"],
  "margin-left": ["5px", "0"],
  "margin-inline-start": ["7px", "1px"],
  border: ["1px solid red", "0"],
  "border-top-width": ["4px"],
  "--v": ["green", "tan", " tan"],
  all: ["unset", "revert-layer"],
  top: ["0", "1px", "0.5px", "calc(1px + 2.50px)"],
  "animation-name": ["k"],
};
const selectors = [
  ".a", ".b", ".c", ".a.b", "#x", "p", ".c > .a", ".bad:nope", ".a::before", ".b::before", ":is(.a, .b)", ":where(.c)",
  ".a:not(.b)", "p:nth-child(1)", "[class='a']", "P",
];
const list = () => r.some(1, 3, () => r.pick(selectors));
const declaration = () => {
  if (r.next() < 0.01) return "top: revert-rule";
  const p = r.pick(Object.keys(values));
  return `${p}: ${r.pick(values[p])}${r.next() < 0.15 ? " !important" : ""}`;
};
const heads = [
  "@media screen", "@media print", "@media (width > 100px)", "@media (width <= 100px)", "@layer p", "@layer q", "@layer p.r",
  "@supports (display: grid)", "@layer", "@scope (.c)", "@scope", "@container style(--v: tan)", "@starting-style", "@new",
];
const alone = [
  "@layer q, p;", "@layer p;", "@keyframes k { from, to { opacity: .5 } }", "@keyframes k { from, to { opacity: .7 } }",
  "@-webkit-keyframes k { from, to { opacity: .2 } }", "@property --v { syntax: '<color>'; inherits: false; initial-value: red }",
  "@namespace 'x';", "@namespace url(http://www.w3.org/1999/xhtml);", "nonsense;", "@font-face { font-family: f }",
];
const rule = (deep = 0) => ({
  on: list(),
  of: r.some(0, 3, () => (deep < 2 && r.next() < 0.15 ? r.pick([nested, block])(deep + 1) : declaration())),
});
const nested = (deep) => {
  const x = rule(deep);
  return { ...x, on: x.on.map((s) => r.pick(["&", "& ", ""]) + (s === "p" || s === "P" ? `:is(${s})` : s)) };
};
const block = (deep = 0) => ({ head: r.pick(heads), of: r.some(0, 3, () => (r.next() < 0.1 ? block(2) : rule(deep))) });
const sheet = () => r.some(1, 7, () => (r.next() < 0.1 ? r.pick(alone) : r.next() < 0.25 ? block() : rule()));

const text = (items, end = "\n") =>
  items
    .map((x) => (typeof x === "string" ? x + (x.endsWith("}") || x.endsWith(";") ? "" : ";") : `${x.head ?? x.on.join(", ")} { ${text(x.of, " ")} }`))
    .join(end);

/** All lists of items, however deep. */
const lists = (items) => [items, ...items.flatMap((x) => (typeof x === "string" ? [] : lists(x.of)))];

const changes = {
  swap: (l) => {
    const i = r.int(l.length - 1);
    if (l.length > 1) [l[i], l[i + 1]] = [l[i + 1], l[i]];
  },
  move: (l) => l.splice(r.int(l.length), 0, ...l.splice(r.int(l.length), 1)),
  repeat: (l) => l.length && l.splice(r.int(l.length + 1), 0, structuredClone(r.pick(l))),
  remove: (l) => l.splice(r.int(l.length), 1),
  split: (l) => {
    const i = l.findIndex((x) => x.on?.length > 1);
    if (i >= 0) l.splice(i, 1, ...l[i].on.map((s) => ({ on: [s], of: structuredClone(l[i].of) })));
  },
  halve: (l) => {
    const i = l.findIndex((x) => x.of?.length > 1);
    if (i >= 0) l.splice(i, 1, { ...l[i], of: l[i].of.slice(0, 1) }, { ...l[i], of: l[i].of.slice(1) });
  },
  turn: (l) => l.forEach((x) => x.on?.reverse()),
  join: (l) => {
    const same = (x, y) => x.of && y?.of && text([{ ...x, of: [] }]) === text([{ ...y, of: [] }]);
    const i = l.findIndex((x, i) => same(x, l[i + 1]));
    if (i >= 0) l.splice(i, 2, { ...l[i], of: [...l[i].of, ...l[i + 1].of] });
  },
  lift: (l) => {
    const i = l.findIndex((x) => x.of);
    if (i >= 0) l.splice(i, 1, ...l[i].of);
  },
};
const debris = ["{", "}", "(", ")", ";", ":", ",", "!", "\\", '"', "/*", "*/", "&", "@", "@media screen", "@layer q;", "@import 'x';"];
const pairs = Array.from({ length: PAIRS }, () => {
  const old = sheet();
  const now = structuredClone(old);
  for (let k = 1 + r.int(3); k > 0; k--) changes[r.pick(Object.keys(changes))](r.pick(lists(now)));
  let both = [text(old), text(now)];
  // Written by another hand.
  if (r.next() < 0.3) both[1] = both[1].replace(/([{};:,(]) +/g, "$1").replace(/ (?=[)}])/g, "").replaceAll("0.5px", ".50px");
  if (r.next() < 0.1) both[1] = both[1].replaceAll(" + ", r.pick([" +", "+", "/**/ + "])).replaceAll("and ", "and");
  if (r.next() < 0.2) {
    // The same thing broken in both, at a line that both have.
    const line = r.pick(both[0].split("\n"));
    const at = r.int(line.length + 1);
    const other = line.slice(0, at) + r.pick(debris) + line.slice(at + r.int(3));
    both = both.map((t) => t.replace(line, () => other));
  }
  return both;
});
const same = oracle(pairs.map(([old, now]) => ({ old, new: now })));
const written = pairs.filter(([a, b], i) => same[i].same && a !== b);

/** Indices of pairs whose computed styles differ. */
async function differing(engine, pairs) {
  const browser = await engine.launch();
  try {
    const page = await browser.newPage();
    await page.setContent(
      `<main>${["", "a", "b", "c", "a b", "a c", "b c", "a b c"]
        .map((c) => `<div class="${c}"><p class="a">t</p><p id="${c === "a" ? "x" : ""}" class="${c}">t</p></div>`)
        .join("")}</main>`,
    );
    return await page.evaluate((pairs) => {
      const style = document.head.appendChild(document.createElement("style"));
      const watch = [
        "color", "--v", "margin-top", "margin-left", "margin-right", "border-top-width", "border-left-width",
        "border-top-style", "border-top-color", "top", "opacity", "animation-name",
      ];
      const main = document.querySelector("main");
      const html = main.innerHTML;
      const snapshot = (css) => {
        style.textContent = css;
        // New elements, as WebKit can keep styles of `@container` for old ones.
        main.innerHTML = html;
        const all = [...main.querySelectorAll("*")];
        return all
          .flatMap((e) => [getComputedStyle(e), getComputedStyle(e, "::before")])
          .map((s) => watch.map((p) => s.getPropertyValue(p)).join("|"))
          .join("\n");
      };
      return pairs.flatMap(([x, y], i) => (snapshot(x) === snapshot(y) ? [] : [i]));
    }, pairs);
  } finally {
    await browser.close();
  }
}

test("the pairs say something", () => {
  assert.ok(written.length > PAIRS / 10, `${written.length} of ${PAIRS} are the same and written differently`);
});

for (const [name, engine] of Object.entries(engines)) {
  test(`${name}: what is proven to be the same is the same`, async (t) => {
    const other = await differing(engine, written);
    assert.deepEqual(other.slice(0, 3).map((i) => written[i]), []);
    // The comparison sees other changes, or it would prove nothing.
    const rest = pairs.filter((_, i) => !same[i].same);
    const seen = await differing(engine, rest);
    assert.ok(seen.length > rest.length / 10, `${seen.length} of ${rest.length}`);
    t.diagnostic(`${written.length} the same; of ${rest.length} others ${seen.length} differ here`);
  });
}
