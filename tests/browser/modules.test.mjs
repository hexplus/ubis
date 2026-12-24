// Which names a CSS Module gives to scripts: what `ubis check` reports as
// missing (UB5002) is exactly what the real compiler does not export.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import postcss from "postcss";
import modules from "postcss-modules";
import { random, seed, ubis } from "./support.mjs";

const r = random(seed + 57);
const names = ["a", "b", "c", "wide", "é", "x1", "big-one", "q_r", "spin", "from", "red"];
const one = () => r.pick(names);
const cls = () => `.${one()}`;
const part = () => r.pick([...Array(8).fill(cls), () => `#${one()}`, () => `:global(${cls()})`, () => `:local(${cls()})`, () => `:not(${cls()})`, () => `:is(${cls()}, :global(${cls()}))`, () => "p", () => `[class~="${one()}"]`, () => `/* ${cls()} */ i`])();
const complex = () => `${r.pick([":global ", ...Array(9).fill("")])}${r.some(1, 3, part).join(r.pick([" ", " > "]))}`;
const body = (depth = 0) => {
  const value = r.pick(["color: red", "--y: .c", "width: 1.5px", "background: url(x.wide)", 'content: ".b"']);
  return `{ ${value}; ${depth < 2 && r.next() < 0.3 ? `& ${cls()} ${body(depth + 1)}` : ""} }`;
};
const rule = () => `${complex()} ${body()}`;
const item = () =>
  r.pick([...Array(8).fill(rule), () => `@media (width > 1px) { ${rule()} }`, () => `@layer l { ${rule()} ${rule()} }`, () => `@keyframes ${one()} { from { top: 0 } 50% { top: 1px } }`, () => `@value ${r.pick(["a", "from", "q_r"])}: 1px;` /* only these letters are known to the compiler */, () => `:export { ${one()}: 1px }`, () => `:global { ${rule()} }`, () => `/* ${rule()} */`, () => `@supports selector(${cls()}) { ${rule()} }`])();

/** How a script asks for a name, and what is written before that. */
const asks = [
  { head: 'import s from "ADDRESS";', ask: (n) => (/^[\p{L}_][\p{L}\w]*$/u.test(n) ? `s.${n}` : `s["${n}"]`) },
  { head: 'import * as s from "ADDRESS";', ask: (n) => `s?.['${n}']` },
  { head: 'import other, * as s from "ADDRESS";', ask: (n) => `s["${n}"]` },
];

const dir = mkdtempSync(join(tmpdir(), "ubis-modules-"));
after(() => rmSync(dir, { recursive: true, force: true }));
const write = (path, text) => {
  mkdirSync(dirname(join(dir, path)), { recursive: true });
  writeFileSync(join(dir, path), text);
};

test(`names that scripts use (seed ${seed})`, async (t) => {
  const expected = new Set();
  const sources = new Map();
  let n = 0;
  let skipped = 0;
  for (let i = 0; i < 400; i++) {
    const css = r.some(1, 5, item).join("\n");
    let exported;
    const plugin = modules({ getJSON: (_, json) => (exported = Object.keys(json)), generateScopedName: "_[local]" });
    try {
      await postcss([plugin]).process(css, { from: join(dir, "x.module.css") });
    } catch {
      skipped++; // such as `:global .a, .b`
      continue;
    }
    n++;
    write(`src/ui/m${i}.module.css`, css);
    sources.set(i, css);
    const { head, ask } = r.pick(asks);
    const address = r.pick([`../ui/m${i}.module.css`, `@/ui/m${i}.module.css`, `../ui/./m${i}.module.css`]);
    const lines = names.map((name) => `const _${names.indexOf(name)} = ${ask(name)};`);
    // Another variable of the same name, in a file of its own.
    write(`src/app/f${i}.tsx`, [head.replace("ADDRESS", address), ...lines].join("\n"));
    write(`src/app/g${i}.tsx`, `${head.replace("ADDRESS", address)}\nconst f = (s) => s.nowhere;`);
    for (const name of names) if (!exported.includes(name)) expected.add(`${i} ${name}`);
  }
  const out = JSON.parse(ubis(["check", ".", "--format", "json"], dir));
  const found = new Set();
  for (const d of out.diagnostics.filter((d) => d.code === "UB5002")) {
    for (const l of d.locations.filter((l) => l.file.startsWith("src/app/"))) {
      const [, kind, i] = /\/([fg])(\d+)\.tsx/.exec(l.file);
      assert.equal(kind, "f", d.message);
      const key = `${i} ${/has no class `(.+)`/.exec(d.message)[1]}`;
      assert(expected.has(key), `${d.message}\n${sources.get(Number(i))}`);
      found.add(key);
    }
  }
  const missed = [...expected].filter((k) => !found.has(k));
  assert.deepEqual(missed.slice(0, 1).map((k) => `${k}\n${sources.get(Number(k.split(" ")[0]))}`), []);
  t.diagnostic(`${n} modules, ${skipped} that do not compile: ${found.size} missing names, ${n * names.length - expected.size} others`);
  assert(n > 200);
});

test("what is composed", () => {
  write("c/a.module.css", ".a { composes: titel from './b.module.css' }\n.b { composes: a c }\n.d { composes: x from global; composes: wide, narrow from './b.module.css' }\n.e { composes: title from './b.module.css' }");
  write("c/b.module.css", ".title { top: 0 }");
  const out = JSON.parse(ubis(["check", "c", "--format", "json"], dir));
  const list = out.diagnostics.filter((d) => d.code === "UB5002").map((d) => `${d.locations[0].line}: ${d.message} (${d.help})`);
  assert.deepEqual(list, [
    "1: `composes: titel`: `c/b.module.css` has no class `titel` (did you mean `title`?)",
    "2: `composes: c`: `c/a.module.css` has no class `c` (the element gets no class, or one called `undefined`)",
    "3: `composes: wide`: `c/a.module.css` has no class `wide` (the element gets no class, or one called `undefined`)",
    "3: `composes: narrow`: `c/b.module.css` has no class `narrow` (the element gets no class, or one called `undefined`)",
  ]);
});
