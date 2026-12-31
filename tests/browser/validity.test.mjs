// What Ubis says no browser accepts: each of them is asked. The other way round
// is only counted, because Ubis does not claim to notice everything.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";
import { engines, oracle, random, seed } from "./support.mjs";

const require = createRequire(import.meta.url);
const { types, properties } = require("css-tree/definition-syntax-data").default ?? require("css-tree/definition-syntax-data");
const spec = require("@webref/css/css.json");

const r = random();
const words = [...new Set(JSON.stringify([types, properties]).toLowerCase().match(/[a-z][a-z0-9-]+/g))];
const names = [...new Set([...Object.keys(properties), ...spec.properties.map((p) => p.name)])].filter((n) => /^[a-z]/.test(n) && n !== "all");
const typo = (w) => {
  const i = r.int(w.length);
  return r.pick([w.slice(0, i) + w.slice(i + 1), w.slice(0, i) + r.pick([..."aeiostn-"]) + w.slice(i), w.slice(0, i) + (w[i + 1] ?? "") + w[i] + w.slice(i + 2)]);
};
// Words of the property's own syntax are often right, and so are their typos nearly.
const own = Object.fromEntries(names.map((n) => [n, (properties[n] ?? "").toLowerCase().match(/(?<![<'a-z-])[a-z][a-z-]+(?![a-z-]*[>'(])/g) ?? ["auto", "none"]]));
const piece = (name) =>
  r.pick([
    () => r.pick(own[name]),
    () => r.pick(own[name]),
    () => typo(r.pick(own[name])),
    () => r.pick(words),
    () => r.pick(["red", "#fff", "#ffff", "#12345", "#gg0", "RED", "Canvas", "transparent", "rgb(1 2 3)", "rgb(1, 2, 3, .5)", "rgb(1 2 3 4)", "rgb(hello)", "hsl(1deg 2% 3%)", "hsl(1, 2%, 3%)", "oklch(.5 .1 20 / 50%)", "lab(1, 2, 3)", "color-mix(in srgb, red, blue)", "rgb(from red r g b)", "rgb(1 2 none)", "hwb(1 2%)"]),
    () => r.pick(["0", "1", "2", "-1", "1.5", "400", "0px", "1px", "-2em", "1.5rem", "10%", "-5%", "1fr", "2s", "-10ms", "45deg", ".5turn", "3dvh", "4cqw", "1Q", "20abc", "3pxx", "1x", "96dpi", "calc(1px + 2%)", "calc(2 * 3)", "min(1px, 2vw)", "calc(1abc)"]),
    () => r.pick(['"a"', '"liga"', "url(a)", 'url("#b")', "linear-gradient(red, blue)", "translate(1px)", "translat(1px)", "rotate(4deg)", "blur(2px)", "cubic-bezier(0, 0, 1, 1)", "steps(2, end)", "fit-content(2px)", "minmax(1px, 1fr)", "repeat(2, 1fr)", "circle(1px)", "[a]", "counter(a)", "inherit", "initial", "unset"]),
    () => r.pick(["/", ","]),
  ])();
const seen = new Set();
while (seen.size < 60_000) {
  const name = r.pick(names);
  const value = r.some(1, r.pick([1, 1, 2, 3]), () => piece(name)).join(" ");
  seen.add(`${name}: ${value}${r.next() < 0.01 ? " !importnat" : ""}`);
}

// Values that follow the grammar of the specifications, which are mostly right.
const { definitionSyntax } = require("css-tree");
const trees = new Map();
const grammar = (text) => trees.get(text) ?? trees.set(text, definitionSyntax.parse(text)).get(text);
const basic = {
  integer: ["1", "2", "0", "-3"], number: ["1", ".5", "0", "-2", "300"], length: ["1px", "0", "-2em", "3dvw", "1Q"], percentage: ["10%", "0%", "-5%"],
  angle: ["45deg", "-.5turn", "0deg"], time: ["1s", "-20ms"], flex: ["1fr", "2.5fr"], resolution: ["2dppx", "96dpi", "2x"], frequency: ["1hz"], dimension: ["1px"],
  string: ['"a"', '"liga"'], ident: ["banana"], "custom-ident": ["banana", "Plum-1"], "dashed-ident": ["--x"], "hex-color": ["#abc", "#abcdef80"], url: ["url(a.png)", 'url("#b")'],
  "custom-property-name": ["--x"], zero: ["0"], "declaration-value": ["1"], "any-value": ["1"], "angle-percentage": ["10%", "2deg"], "length-percentage": ["1px", "20%", "0"],
  "calc-sum": ["1px + 2px", "3 * 4"], "color": ["red", "#fff", "CanvasText", "rgb(1 2 3)", "hsl(120deg 50% 50% / .5)", "oklch(50% .1 30)", "currentColor"],
};
const derive = (n, depth) => {
  if (depth > 24) throw new Error("deep");
  const go = (x) => derive(x, depth + 1);
  switch (n.type) {
    case "Group": {
      const terms = n.terms;
      if (n.combinator === "|") return go(r.pick(terms));
      if (n.combinator === " ") return terms.map(go).join(" ");
      const all = terms.map((t) => [r.next(), t]).sort((a, b) => a[0] - b[0]).map((t) => t[1]);
      return all.slice(0, n.combinator === "&&" ? all.length : 1 + r.int(all.length)).map(go).join(" ");
    }
    case "Multiplier": {
      const max = n.max === 0 ? n.min + 2 : Math.min(n.max, n.min + 2);
      return Array.from({ length: n.min + r.int(max - n.min + 1) }, () => go(n.term)).join(n.comma ? ", " : " ");
    }
    case "Type": return basic[n.name] ? r.pick(basic[n.name]) : n.name.endsWith("()") || types[n.name] ? go(grammar(types[n.name])) : go(grammar(properties[n.name]));
    case "Property": return go(grammar(properties[n.name]));
    case "Keyword": return n.name;
    case "Function": return `${n.name}(`;
    case "Token": return n.value;
    case "String": return n.value;
    case "Comma": return ",";
    default: throw new Error(n.type);
  }
};
for (const name of names.filter((n) => properties[n]))
  for (let k = 0; k < 90; k++)
    try {
      const value = derive(grammar(properties[name]), 0).replace(/\( /g, "(").trim();
      if (value && value.length < 300) seen.add(`${name}: ${value}`);
    } catch {}
const list = [...seen];

/** Which of these does an engine keep? */
const kept = (page, list) =>
  page.evaluate((list) => {
    const e = document.createElement("div");
    return list.map((d) => {
      e.setAttribute("style", d);
      return e.style.length > 0;
    });
  }, list);

const selectors = (() => {
  const known = [...new Set(spec.selectors.map((s) => s.name.replace(/\(.*/, "")))].filter((n) => /^::?[a-z]/.test(n));
  const inside = ["", "", "(a)", "(2n)", "(ltr)", "(*)", "(select)"];
  const out = new Set();
  while (out.size < 4000) {
    const name = r.pick(known);
    const colons = name.match(/^:+/)[0];
    const bare = name.slice(colons.length);
    out.add(`a${r.next() < 0.1 ? "::" : colons}${r.next() < 0.5 ? bare : typo(bare)}${r.pick(inside)}${r.next() < 0.1 ? ":hover" : ""}`);
  }
  return [...out].filter((s) => !s.includes(":-") && !/:$|:\(/.test(s));
})();

const [found, dropped] = oracle([
  { judge: list.map((d) => `a { ${d} }`).join("\n") },
  { judge: selectors.map((s) => `${s} {}`).join("\n") },
]);
// A message is given once for each name, so its other places count too.
const reported = new Map(found.flatMap((f) => f.lines.map((l) => [l - 1, f])));

for (const [name, engine] of Object.entries(engines))
  test(`${name} accepts nothing that is reported (seed ${seed})`, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    const page = await browser.newPage();
    // Without this, old rules apply, by which `width: 2` is two pixels.
    await page.setContent("<!doctype html>");
    const keeps = await kept(page, list);
    const wrong = [...reported].filter(([i]) => keeps[i]).map(([i, f]) => `${list[i]} — ${f.message}`);
    const bad = keeps.filter((k) => !k).length;
    t.diagnostic(`${reported.size} reported of ${bad} that ${name} drops, and of none of the ${keeps.filter(Boolean).length} it accepts`);
    assert.deepEqual(wrong.slice(0, 10), [], `${wrong.length} wrong`);
    assert.ok(reported.size > 5000 && bad < list.length - 9000, `${reported.size}, ${bad}`);

    const supports = await page.evaluate((all) => all.map((s) => CSS.supports(`selector(${s})`)), selectors);
    const wrongSelectors = dropped.flatMap((f) => f.lines.filter((l) => supports[l - 1]).map((l) => `${selectors[l - 1]} — ${f.message}`));
    t.diagnostic(`${dropped.length} names in selectors reported of ${supports.filter((s) => !s).length} selectors dropped`);
    assert.deepEqual(wrongSelectors.slice(0, 10), [], `${wrongSelectors.length} wrong`);
    assert.ok(dropped.length > 500, String(dropped.length));
  });
