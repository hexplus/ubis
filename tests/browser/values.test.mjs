// `prune` must never leave out a value that a script uses. Random scripts run here, with
// variables that hide each other, tables, functions and data from outside.
import assert from "node:assert/strict";
import { test } from "node:test";
import { oracle, random, seed } from "./support.mjs";

const r = random();
const values = ["amber", "birch", "cedar", "dune", "ember", "fjord", "grove", "heath"];
// These arrive at run time only: their names are not in any script.
const outside = ["inlet", "jungle", "knoll"];
const css = `@recipe btn { @axis tone(plain, ${[...values, ...outside].join(", ")}, undefined, false, true, null) default(plain); ${[...values, ...outside, "undefined", "false", "true", "null"].map((v) => `@variant tone(${v}) { color: red }`).join(" ")} }`;
const names = ["a", "b", "c", "d"];
const name = () => r.pick(names);
const tables = ["T", "U"];
const functions = ["f", "g"];
const rare = (n, x, otherwise) => (r.int(n) === 0 ? x() : otherwise());

const text = () => (r.int(5) ? `"${r.pick(values)}"` : `\`${r.pick(values)}\``);
const condition = () => r.pick(["on()", "!on()", "on() === on()", `${name()} === "amber"`, "(on(), on())"]);
/** Something that should give a string. */
const expression = (depth = 2) => {
  if (!depth) return r.int(3) ? text() : name();
  const e = () => expression(depth - 1);
  return rare(40, () => "data()", () =>
    r.pick([
      text, text, name, name, name,
      () => `${condition()} ? ${e()} : ${e()}`,
      () => `(${e()})`,
      () => `(${condition()} && ${e()})`,
      () => `(${e()} ?? ${e()})`,
      () => `(${e()} || ${e()})`,
      () => `${r.pick(tables)}[key()]`,
      () => `${r.pick(tables)}?.x`,
      () => `{ x: ${e()}, y: ${e()} }[key()]`,
      () => `[${e()}, ${e()}][on() ? 0 : 1]`,
      () => `${r.pick(functions)}(${e()})`,
      () => `${r.pick(functions)}(${e()}, ${e()})`,
      () => `[${e()}, on() && ${e()}].filter(Boolean).join(" ")`,
      () => `\`\${${e()}} \${${e()}}\``,
      () => `${e()}.trim()`,
    ])(),
  );
};
const use = () => `classes("btn", { tone: ${expression()} });`;
const table = () => r.pick([
  () => `{ x: ${expression(1)}, y: ${expression(1)} }`,
  () => `{ x: ${text()}, "y": ${text()} }`,
  () => `Object.freeze({ x: ${text()}, y: ${text()} })`,
  () => `{ ...${r.pick(tables)}, y: ${text()} }`,
  () => { const n = name(); return `{ ${n}, x: ${text()} }`; },
])();
const pattern = (n) => r.pick([`{ ${n} }`, `{ x: ${n} }`, `{ y, x: ${n} = "amber" }`, `[${n}]`, `[, ${n}]`, `{ ${n} = "birch" }`]);
const body = (depth) => r.some(1, 2, () => statement(depth)).join("\n");
const params = () => r.pick([
  () => name(), () => name(),
  () => { const [x, y] = r.pick([["a", "b"], ["c", "d"], ["b", "a"]]); return `${x}, ${y}`; },
  () => `${name()} = ${text()}`,
  () => `...${name()}`,
  () => `${pattern(name())} = {}`,
])();
const statement = (depth) => {
  const inner = () => (depth ? body(depth - 1) : use());
  return r.pick([
    use, use,
    () => `${r.pick(["const", "const", "let", "var"])} ${name()} = ${expression()};`,
    () => `const ${name()} = ${expression()}`,
    () => `let ${name()};`,
    () => `let ${name()} = ${text()}, ${name()} = ${expression()};`,
    () => `const ${r.pick(tables)} = ${table()};`,
    () => `const ${pattern(name())} = ${r.pick(["dataObject()", r.pick(tables)])};`,
    () => `${name()} = ${expression()};`,
    () => `${name()} ${r.pick(["+=", "||=", "??=", "&&="])} ${expression()};`,
    () => rare(3, () => `${r.pick(tables)}.x = ${expression()};`, use),
    () => rare(3, () => `change(${r.pick(tables)});`, use),
    () => rare(3, () => `Object.assign(${r.pick(tables)}, dataObject());`, use),
    () => `({ x: ${name()} } = ${r.pick(["dataObject()", r.pick(tables)])});`,
    () => `if (${condition()}) { ${inner()} } else { ${inner()} }`,
    () => `{ ${inner()} }`,
    () => `for (const ${name()} of [${expression(1)}, ${text()}]) { ${inner()} }`,
    () => `for (${name()} of [${expression(1)}]) { ${inner()} }`,
    () => `function ${r.pick([...functions, name()])}(${params()}) { ${inner()}\nreturn ${expression()}; }`,
    () => `const ${r.pick(functions)} = (${params()}) => ${expression()};`,
    () => `const ${r.pick(functions)} = ${name()} => { ${inner()} return ${expression()} };`,
    () => `const ${r.pick(functions)} = function (${params()}) { if (${condition()}) return ${expression()}; ${inner()} };`,
    () => `[${expression(1)}, data()].map((${params()}) => { ${inner()} });`,
    () => `[${expression(1)}].forEach(${name()} => { ${inner()} });`,
    () => `call(${r.pick(functions)});`,
    () => `${r.pick(functions)}(${expression(1)});`,
    () => `try { ${inner()} throw data(); } catch (${name()}) { ${inner()} }`,
    () => `// ${name()} = "${name()}" it's\n${use()}`,
    () => `const re = /["'\`]${name()}/.test("x${name()}"); ${use()}`,
  ])();
};
// Every name exists, if nothing nearer hides it.
const around = () => `${r.pick(["const", "let"])} a = ${text()}; const b = ${text()}; let c = ${text()}; const d = ${r.pick([text(), text(), text(), "data()"])};
const T = { x: ${text()}, y: ${text()} }; const U = { x: ${text()}, y: ${r.pick([text(), text(), text(), "data()"])} };
const f = (a) => ${expression(1)}; function g(b, c) { ${use()} return ${expression(1)} }`;

const COUNT = 30_000;
const programs = [];
while (programs.length < COUNT) {
  const js = `${around()}\n{ ${body(r.int(3))} }\n${r.int(2) ? body(1) : ""}`;
  let run;
  // Many declare a name twice, and are no scripts at all.
  try { run = new Function("classes", "on", "key", "data", "dataObject", "change", "call", `"use strict";\n${js}`); } catch { continue; }
  programs.push({ js, run });
}
const answers = oracle(programs.map(({ js }) => ({ ubis: css, scripts: { "a.js": js } })));

test(`no value that is used is left out (seed ${seed})`, () => {
  let used = 0;
  let left = 0;
  for (const [i, { js, run }] of programs.entries()) {
    const out = new Set(answers[i].values);
    assert.equal(answers[i].recipes, 0, js);
    if (!out.size) continue;
    left++;
    for (let round = 0; round < 6; round++) {
      let steps = 0;
      const step = (x) => { if (++steps > 400) throw new Error("long enough"); return x; };
      const data = () => step(r.pick(outside));
      const dataObject = () => ({ x: data(), y: data(), a: data(), b: data(), c: data(), d: data(), 0: data(), 1: data(), [Symbol.iterator]: () => [data(), data()][Symbol.iterator]() });
      const classes = (_, { tone }) => {
        used++;
        step();
        if (Array.isArray(tone) || Object(tone) === tone) return "";
        assert(!out.has(String(tone)), `${tone} is used, but left out: ${[...out]}\n${js}`);
        return "btn";
      };
      try {
        run(classes, () => step(r.int(2) === 0), () => r.pick(["x", "y"]), data, dataObject, (t) => { try { t.x = data(); } catch (e) { if (/long/.test(e)) throw e; } }, (f) => f(data(), data()));
      } catch (e) {
        if (e instanceof assert.AssertionError) throw e; // others are only bad luck
      }
    }
  }
  console.log(`# ${left} of ${COUNT} scripts with something left out, ${used} uses`);
  assert(left > COUNT / 50 && used > COUNT / 10);
});
