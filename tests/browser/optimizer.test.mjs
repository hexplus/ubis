// Original and optimized CSS must compute to the same styles.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { engines, oracle, random, root, seed } from "./support.mjs";

const SHEETS = 400;
const r = random(seed + 1);
const values = {
  color: ["red", "blue", "var(--v)", "not-a-color", "inherit"],
  margin: ["0", "3px", "1px 2px"],
  "margin-left": ["5px", "0"],
  "margin-inline-start": ["7px", "1px"],
  border: ["1px solid red", "0"],
  "border-top-width": ["4px"],
  "--v": ["green", "tan"],
  display: ["block", "-webkit-box", "grid"],
};
const declaration = () => {
  const p = r.pick(Object.keys(values));
  return `${p}: ${r.pick(values[p])}${r.next() < 0.15 ? " !important" : ""}`;
};
const selector = () => r.pick([".a", ".b", ".c", ".a, .b", ".a.b", "#x", "p", ".c > .a", ".bad:nope", ".a::before"]);
const rule = () => {
  const nested = r.next() < 0.1 ? "; &.c { color: tan }" : "";
  return `${selector()} { ${r.some(0, 3, declaration).join("; ")}${nested}${r.pick(["", ";"])} }`;
};
const block = () =>
  `${r.pick(["@media screen", "@media print", "@layer p", "@layer q", "@supports (display: grid)", "@layer"])} {\n${r.some(1, 4, rule).join("\n")}\n}`;
const random_sheets = Array.from({ length: SHEETS }, () =>
  r.some(3, 14, () => (r.next() < 0.2 ? block() : rule())).join(r.pick(["\n", " ", "\n\n"])),
);
// The safety argument rests on splitting broken CSS the way browsers do, so
// break some: only sheets that still get rewritten say anything.
const debris = [
  "{", "}", "(", ")", "[", "]", ";", ":", ",", "!", "\\", '"', "'", "/*", "*/", "<!--", "-->", "url(", "\n", "&", "@",
  "@media screen", "@layer q;", "@x;", "@import 'x';", "@charset 'x';", "@font-face", "{}", ".a", "--v:", "\\7b ", "\u00e9", "\0",
];
const break_up = (css) => {
  for (let k = 1 + r.int(4); k > 0; k--) {
    const at = r.int(css.length + 1);
    css = css.slice(0, at) + (r.next() < 0.75 ? r.pick(debris) : "") + css.slice(at + (r.next() < 0.5 ? r.int(6) : 0));
  }
  return css;
};
const broken_sheets = Array.from({ length: 6 * SHEETS }, () => break_up(r.some(3, 14, () => (r.next() < 0.2 ? block() : rule())).join("\n")));
const broken = oracle(broken_sheets.map((css) => ({ css })))
  .map((a, i) => ({ ...a, before: broken_sheets[i] }))
  .filter((a) => a.rewrites);
const dir = `${root}fixtures/css/`;
const names = readdirSync(dir).filter((f) => f.endsWith(".css"));
const sheets = [...names.map((f) => readFileSync(dir + f, "utf8")), ...random_sheets];
const answers = oracle(sheets.map((css) => ({ css })));

/** Indices of sheets whose computed styles differ, per pair [before, after]. */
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
        "color", "display", "--v", "margin-top", "margin-right", "margin-left", "margin-bottom",
        "border-top-width", "border-left-width", "border-top-style", "border-top-color",
        "padding-left", "padding-top", "background-color", "background-image", "opacity", "width",
      ];
      const all = [...document.querySelectorAll("main *")];
      const snapshot = (css) => {
        style.textContent = css;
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

test("the corpus triggers rewrites and the verifier accepts them", (t) => {
  const changed = answers.filter((a) => a.rewrites).length;
  t.diagnostic(`${changed} of ${sheets.length} sheets rewritten`);
  assert.ok(changed > SHEETS / 4);
  assert.equal(answers.filter((a) => a.rejected).length, 0);
});

for (const [name, engine] of Object.entries(engines))
  test(`same computed styles in ${name} (seed ${seed + 1})`, async () => {
    const bad = await differing(engine, sheets.map((s, i) => [s, answers[i].css]));
    assert.deepEqual(bad.map((i) => names[i] ?? sheets[i]), []);
  });

for (const [name, engine] of Object.entries(engines))
  test(`same computed styles for broken CSS in ${name} (seed ${seed + 1})`, async (t) => {
    t.diagnostic(`${broken.length} broken sheets rewritten`);
    assert.ok(broken.length > SHEETS);
    assert.equal(broken.filter((b) => b.rejected).length, 0);
    const bad = await differing(engine, broken.map((b) => [b.before, b.css]));
    assert.deepEqual(bad.map((i) => broken[i]), []);
  });

test("the comparison notices an unsafe rewrite", async () => {
  // Keep the first of each repeated rule instead of the last.
  const unsafe = (css) => {
    const seen = new Set();
    return css.replace(/^.*\{.*\}$/gm, (l) => (seen.has(l) ? "" : (seen.add(l), l)));
  };
  const pairs = [[".a{color:red}\n.b{color:blue}\n.a{color:red}", ""]];
  pairs[0][1] = unsafe(pairs[0][0]);
  assert.deepEqual(await differing(engines.chromium, pairs), [0]);
});

// Imports load later, so these are whole pages rather than style changes.
const sheet = "data:text/css,.a%7Bcolor:rgb(1,2,3)%7D";
const headers = [
  `.empty {} @import url("${sheet}");`,
  `.b { top: 0 } @import url("${sheet}"); .b { top: 0 }`,
  `.empty {} @namespace url("urn:none"); .a { color: rgb(1, 2, 3) }`,
];
const color = async (page, css) => {
  await page.setContent(`<style>${css}</style><p class="a">t</p>`);
  return page.locator(".a").evaluate((e) => getComputedStyle(e).color);
};

for (const [name, engine] of Object.entries(engines))
  test(`ignored header rules stay ignored in ${name}`, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    const page = await browser.newPage();
    for (const [i, { css, rejected }] of oracle(headers.map((css) => ({ css }))).entries()) {
      assert.equal(rejected, false);
      const before = await color(page, headers[i]);
      assert.equal(await color(page, css), before, css);
      // Without the leading rule the page does change, so this can fail.
      const unsafe = headers[i].replace(/^[^}]*\} /, "");
      assert.notEqual(await color(page, unsafe), before, unsafe);
    }
  });
