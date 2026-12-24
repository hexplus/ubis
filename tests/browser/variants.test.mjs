// Random recipes, compared with a ten-line model of what a selection means:
// the last definition that applies wins. Class order, the spelling of a
// modifier, and leaving out a default must not matter.
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { engines, random, root, seed, ubis } from "./support.mjs";

const GROUPS = 120;
const PICKS = 24;
const r = random();
const initial = { order: "0", "z-index": "auto", "flex-grow": "0", "flex-shrink": "1" };
const names = Object.keys(initial);
const shuffle = (list) => list.map((v) => [r.next(), v]).sort((a, b) => a[0] - b[0]).map(([, v]) => v);

let next = 1;
const block = () => Object.fromEntries(r.some(1, 2, () => [r.pick(names), String(next++)]));
const text = (b) => Object.entries(b).map(([k, v]) => `${k}: ${v};`).join(" ");

let source = "";
const groups = Array.from({ length: GROUPS }, (_, g) => {
  // Few value names, so that axes often share one and it becomes ambiguous.
  const pool = ["tone", "size", "edge", "fill"].map((name) => {
    const values = shuffle(["on", "off", "sm", "lg", "x_1"]).slice(0, 2 + r.int(2));
    return { name, values, fallback: r.next() < 0.6 ? r.pick(values) : null };
  });
  const recipe = (name, compose) => {
    const axes = shuffle(pool).slice(0, 1 + r.int(3));
    const rules = [{ when: [], set: block() }];
    for (const a of axes)
      for (const v of a.values) if (r.next() < 0.8) rules.push({ when: [[a.name, [v]]], set: block() });
    for (let k = r.int(3); k > 0 && axes.length > 1; k--)
      rules.push({ when: shuffle(axes).slice(0, 2).map((a) => [a.name, shuffle(a.values).slice(0, 1 + r.int(2))]), set: block() });
    source += `@recipe ${name} {\n${compose ? `  @compose ${compose};\n` : ""}`;
    for (const a of axes) source += `  @axis ${a.name}(${a.values.join(", ")})${a.fallback ? ` default(${a.fallback})` : ""};\n`;
    for (const { when, set } of rules)
      source += when.length
        ? `  @variant ${when.map(([a, v]) => `${a}(${v.join(", ")})`).join(" ")} { ${text(set)} }\n`
        : `  ${text(set)}\n`;
    source += "}\n";
    return { name, axes, rules };
  };
  const p = recipe(`g${g}-p`);
  const q = recipe(`g${g}-q`);
  const z = recipe(`g${g}-z`, `${p.name}, ${q.name}`);
  return { pool, parts: { p: [p], q: [q], z: [p, q, z] } };
});

// Slots follow the nearest root, however roots are nested. The generated
// selectors promise that for three alternating levels.
const trees = Array.from({ length: 80 }, (_, g) => {
  const name = `t${g}`;
  const values = ["on", "off", "sm"].slice(0, 2 + r.int(2));
  const axes = ["tone", "size"].slice(0, 1 + r.int(2)).map((n) => ({ name: n, values, fallback: r.next() < 0.6 ? r.pick(values) : null }));
  const rules = [{ when: [], set: block() }];
  for (const a of axes) for (const v of a.values) if (r.next() < 0.8) rules.push({ when: [[a.name, [v]]], set: block() });
  if (axes.length > 1) rules.push({ when: axes.map((a) => [a.name, [r.pick(a.values)]]), set: block() });
  source += `@recipe ${name} {\n  @slot part { ${text(rules[0].set)} }\n`;
  for (const a of axes) source += `  @axis ${a.name}(${values.join(", ")})${a.fallback ? ` default(${a.fallback})` : ""};\n`;
  for (const { when, set } of rules.slice(1))
    source += `  @variant ${when.map(([a, v]) => `${a}(${v})`).join(" ")} { @slot part { ${text(set)} } }\n`;
  source += "}\n";
  // Each case is a chain of roots, outermost first, with parts at every level.
  const chains = Array.from({ length: 12 }, () =>
    r.some(1, 3, () => {
      const chosen = Object.fromEntries(axes.filter(() => r.next() < 0.7).map((a) => [a.name, r.pick(a.values)]));
      const want = { ...initial };
      for (const { when, set } of rules)
        if (when.every(([a, v]) => v.includes(chosen[a] ?? axes.find((x) => x.name === a).fallback))) Object.assign(want, set);
      return {
        // With two axes the values are shared, so the short form is ambiguous.
        new: [name, ...Object.entries(chosen).map(([a, v]) => (axes.length > 1 ? `${a}:${v}` : v))].join(" "),
        attrs: Object.fromEntries(Object.entries(chosen).map(([a, v]) => [`data-ubis-${a}`, v])),
        wrap: r.int(3),
        want,
      };
    }),
  );
  return { name, chains };
});

const dir = join(root, "tests/browser/test-results/variants");
mkdirSync(join(dir, "in"), { recursive: true });
writeFileSync(join(dir, "in/all.ubis.css"), source);
ubis(["compile", "--input", join(dir, "in"), "--out-dir", join(dir, "new")]);
ubis(["compile", "--legacy-attributes", "--input", join(dir, "in"), "--out-dir", join(dir, "legacy")]);
const { classes } = await import(pathToFileURL(join(dir, "new/recipes.js")));
const { default: manifest } = await import(pathToFileURL(join(dir, "new/ubis.manifest.json")), { with: { type: "json" } });

const cases = [];
let qualifiedOnly = 0;
groups.forEach(({ pool, parts }, g) => {
  for (let k = 0; k < PICKS; k++) {
    const part = r.pick(["p", "q", "z", "z"]);
    const recipes = parts[part];
    const name = `g${g}-${part}`;
    const axes = pool.filter((a) => recipes.some((x) => x.axes.includes(a)));
    const chosen = Object.fromEntries(axes.filter(() => r.next() < 0.7).map((a) => [a.name, r.pick(a.values)]));
    const active = Object.fromEntries(axes.map((a) => [a.name, chosen[a.name] ?? a.fallback]));

    const want = { ...initial };
    for (const { rules } of recipes)
      for (const { when, set } of rules)
        if (when.every(([a, values]) => values.includes(active[a]))) Object.assign(want, set);

    const table = manifest.recipes[name].axes;
    const spell = ([a, v]) => {
      const { modifier, qualified } = table[a].values[v];
      if (modifier === qualified) qualifiedOnly++;
      return r.pick([modifier, qualified]);
    };
    const own = recipes.map((x) => x.name);
    const add = (how, sheet, list, attrs = {}) => cases.push({ how, sheet, class: shuffle([...list, "other"]).join(" "), attrs, want });
    const entries = Object.entries(chosen);
    const attributes = (e) => Object.fromEntries(e.map(([a, v]) => [`data-ubis-${a}`, v]));
    add("classes", "new", [...own, ...entries.map(spell)]);
    add("helper", "new", classes(name, chosen).split(" "));
    add("explicit defaults", "new", [...own, ...Object.entries(active).filter(([, v]) => v).map(spell)]);
    add("classes, legacy build", "legacy", [...own, ...entries.map(spell)]);
    add("legacy markup", "legacy", own.map((n) => `ubis-${n}`), attributes(entries));
    // A class beats the attribute of the same axis, whatever that says.
    const stale = entries.map(([a]) => [a, r.pick([...pool.find((x) => x.name === a).values, "junk"])]);
    add("both", "legacy", [...own, ...entries.map(spell)], attributes(stale));
  }
  // Without a recipe, modifiers mean nothing.
  cases.push({ how: "no recipe", sheet: "new", class: "on off sm lg x_1 tone:on size:lg", attrs: {}, want: initial });
});

test("the generator exercises ambiguous modifiers", () => assert.ok(qualifiedOnly > 200, String(qualifiedOnly)));

for (const [name, engine] of Object.entries(engines))
  test(`selections render as modelled in ${name} (seed ${seed})`, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    for (const sheet of ["new", "legacy"]) {
      const page = await browser.newPage();
      await page.addStyleTag({ path: join(dir, sheet, "ubis.css") });
      const mine = cases.filter((c) => c.sheet === sheet);
      const wrong = await page.evaluate(
        ({ mine, names }) => {
          // One element throughout: every case is also a dynamic change.
          const e = document.body.appendChild(document.createElement("div"));
          const wrong = [];
          for (const c of mine) {
            for (const a of [...e.attributes]) e.removeAttribute(a.name);
            e.className = c.class;
            for (const [k, v] of Object.entries(c.attrs)) e.setAttribute(k, v);
            const s = getComputedStyle(e);
            const got = Object.fromEntries(names.map((n) => [n, s.getPropertyValue(n)]));
            if (names.some((n) => got[n] !== c.want[n])) wrong.push({ ...c, got });
          }
          return wrong;
        },
        { mine, names },
      );
      t.diagnostic(`${sheet}: ${mine.length} cases`);
      assert.deepEqual(wrong.slice(0, 3), [], `${wrong.length} wrong`);
    }
  });

for (const [name, engine] of Object.entries(engines))
  test(`slots follow the nearest root in ${name} (seed ${seed})`, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    for (const how of ["classes", "legacy build", "legacy markup"]) {
      const page = await browser.newPage();
      await page.addStyleTag({ path: join(dir, how === "classes" ? "new" : "legacy", "ubis.css") });
      const { wrong, count } = await page.evaluate(
        ({ trees, names, legacy }) => {
          const wrong = [];
          let count = 0;
          const add = (up, className, attrs = {}) => {
            const e = up.appendChild(document.createElement("div"));
            e.className = className;
            for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
            return e;
          };
          for (const { name, chains } of trees)
            for (const chain of chains) {
              const host = add(document.body, "");
              let at = host;
              const parts = [];
              for (const level of chain) {
                at = legacy ? add(at, `ubis-${name}`, level.attrs) : add(at, level.new);
                for (let k = level.wrap; k > 0; k--) at = add(at, "other");
                parts.push([level, add(at, legacy ? `ubis-${name}__part` : `${name}__part`)]);
              }
              for (const [level, part] of parts) {
                count++;
                const s = getComputedStyle(part);
                const got = Object.fromEntries(names.map((n) => [n, s.getPropertyValue(n)]));
                if (names.some((n) => got[n] !== level.want[n])) wrong.push({ name, chain: chain.map((l) => l.new), level: level.new, want: level.want, got });
              }
              host.remove();
            }
          return { wrong, count };
        },
        { trees, names, legacy: how === "legacy markup" },
      );
      t.diagnostic(`${how}: ${count} slots`);
      assert.deepEqual(wrong.slice(0, 3), [], `${wrong.length} wrong`);
    }
  });
