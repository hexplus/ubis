// Generates crates/cascade/src/property_data.rs by asking real browsers which
// longhands each property writes. The union over engines over-approximates
// write-sets, which is the safe direction for conflict analysis.
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
const { chromium, firefox, webkit } = createRequire(
  new URL("../tests/browser/package.json", import.meta.url),
)("playwright");

// Values to try, from what gen-validity.mjs found.
const validity = readFileSync(new URL("../crates/analysis/src/validity_data.rs", import.meta.url), "utf8");
const words = [.../WORDS: &\[&str\] = &\[\n([^]*?)\n\];/.exec(validity)[1].matchAll(/"(.*)",/g)].map((m) => m[1].split(" "));
const own = Object.fromEntries([...validity.matchAll(/^ {4}\("(\S+)", \d+, \d+, (\d+)\),$/gm)].map((m) => [m[1], words[m[2]]]));

/** Pairs of properties that set the same, although neither says so: which one
 * comes last decides. */
const pairs = (own) => {
  const el = document.body.appendChild(document.createElement("div"));
  const general = ["7px", "3", "0.5", "7%", "#123456", '"x"', "url(#a)", "2s", "20deg", "blur(1px)", "square", "circle(1px)", "scale(2)", "x-y"];
  const names = new Set();
  for (const key in el.style) {
    if (typeof el.style[key] !== "string" || key === "cssText" || key === "cssFloat") continue;
    const n = key.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
    names.add(/^(webkit|moz|ms)-/.test(n) ? "-" + n : n);
  }
  const computed = getComputedStyle(el);
  const read = (css, list) => ((el.style.cssText = css), list.map((n) => computed.getPropertyValue(n)));
  const all = [...names];
  const before = read("", all);
  // For each property, values that are seen, and what else they change.
  const seen = new Map();
  for (const [i, n] of all.entries()) {
    const values = [...new Set([...general, ...(own[n] ?? own[n.replace(/^-(webkit|moz)-/, "")] ?? [])])].filter((v) => CSS.supports(n, v));
    const found = [];
    for (const v of values) {
      const now = read(`${n}: ${v}`, all);
      if (now[i] === before[i]) continue;
      found.push([v, new Set(all.filter((m, k) => m !== n && now[k] !== before[k]))]);
      if (found.length === 3) break;
    }
    if (found.length) seen.set(n, found);
  }
  const out = [];
  for (const [a, x] of seen)
    for (const b of new Set(x.flatMap((f) => [...f[1]]))) {
      const y = seen.get(b);
      if (!y || a > b && y.some((f) => f[1].has(a))) continue;
      const differs = [...x.map((f) => f[0]), "initial"].some((v) => [...y.map((f) => f[0]), "initial"].some((w) => {
        const [one, two] = [`${a}: ${v}`, `${b}: ${w}`];
        return read(`${one}; ${two}`, [a, b]).join() !== read(`${two}; ${one}`, [a, b]).join();
      }));
      if (differs) out.push([a, b]);
    }
  return out;
};

const probe = () => {
  const el = document.createElement("div");
  const names = new Set();
  for (const key in el.style) {
    if (typeof el.style[key] !== "string" || key === "cssText") continue;
    let n = key === "cssFloat" ? "float" : key.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
    if (/^(webkit|moz|ms)-/.test(n)) n = "-" + n;
    names.add(n);
  }
  const out = {};
  for (const n of names) {
    el.style.cssText = "";
    el.style.setProperty(n, "initial");
    const set = [...el.style];
    if (set.length) out[n] = set;
  }
  return out;
};

const results = await Promise.all(
  [chromium, firefox, webkit].map(async (type) => {
    const browser = await type.launch();
    const page = await browser.newPage();
    const data = await page.evaluate(probe);
    await page.setContent("<!doctype html><body>");
    const same = await page.evaluate(pairs, own);
    const label = `${type.name()} ${browser.version()}`;
    await browser.close();
    return { label, data, same };
  }),
);

const sets = new Map();
for (const { data } of results)
  for (const [name, longhands] of Object.entries(data)) {
    const set = sets.get(name) ?? new Set();
    longhands.forEach((l) => set.add(l));
    sets.set(name, set);
  }
// Logical names are left to property.rs, as they depend on the direction of text.
const logical = (n) => [n, ...(sets.get(n) ?? [])].some((l) => /inline|block|logical|(start|end)-(start|end)/.test(l));
const met = (a, b) => [...sets.get(a)].some((l) => sets.get(b).has(l));
const joined = results.flatMap((r) => r.same).filter(([a, b]) => sets.has(a) && sets.has(b) && !logical(a) && !logical(b) && !met(a, b));
const wrote = new Map([...sets].map(([n, set]) => [n, [...set]]));
for (const [a, b] of joined) {
  wrote.get(a).forEach((l) => sets.get(b).add(l));
  wrote.get(b).forEach((l) => sets.get(a).add(l));
}
// An engine may treat as shorthand what another treats as longhand. Expand to
// a fixed point and keep the property's own name so both readings overlap.
for (let changed = true; changed; ) {
  changed = false;
  for (const set of sets.values())
    for (const l of [...set])
      for (const m of sets.get(l) ?? [])
        if (!set.has(m)) { set.add(m); changed = true; }
}
sets.delete("all");
const byName = (a, b) => (a < b ? -1 : 1);
const names = [...sets.keys()].sort(byName);
const single = (n) => sets.get(n).size === 1 && sets.get(n).has(n);
const longhands = new Set(names.filter(single));
for (const s of sets.values()) for (const l of s) if (!sets.has(l) || single(l)) longhands.add(l);
const expansions = names.filter((n) => !single(n));
const q = (s) => JSON.stringify(s);

writeFileSync(
  new URL("../crates/cascade/src/property_data.rs", import.meta.url),
  `// @generated by tools/gen-properties.mjs. Do not edit.
// Sources: ${results.map((r) => r.label).join(", ")}.

/// Properties that write something other than exactly themselves.
#[rustfmt::skip]
pub static EXPANSIONS: &[(&str, &[&str])] = &[
${expansions.map((n) => `    (${q(n)}, &[${[...sets.get(n)].sort(byName).map(q).join(", ")}]),`).join("\n")}
];

#[rustfmt::skip]
pub static LONGHANDS: &[&str] = &[
${[...longhands].sort(byName).map((n) => `    ${q(n)},`).join("\n")}
];
`,
);
console.log(results.map((r) => `${r.label}: ${Object.keys(r.data).length}`).join("\n"));
console.log("the same:", [...new Set(joined.map((p) => p.join(" = ")))].join(", "));
console.log(`expansions ${expansions.length}, longhands ${longhands.size}`);
