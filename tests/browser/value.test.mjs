// What `explain --html` says about values, with the page's own stylesheets,
// custom properties, `style` attributes and inheritance, must be so in browsers.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { test } from "node:test";
import { promisify } from "node:util";
import { engines, random, root, seed, serve } from "./support.mjs";

const PAGES = 45;
const r = random(seed + 311);
const maybe = (p, f) => (r.next() < p ? f() : "");
const names = ["--a", "--b", "--c", "--d"];
const colors = ["red", "tan", "rgb(1, 2, 3)", "#123456", "blue"];
const lengths = ["1px", "7px", "12px", "0"];
/** A value with custom properties in it. */
const of = (list, depth = 0) => {
  const k = r.next();
  if (k < 0.45 || depth > 2) return r.pick(list);
  if (k < 0.52) return r.pick(["inherit", "unset", "initial", "revert"]);
  return `var(${r.pick(names)}${maybe(0.5, () => `, ${of(list, depth + 1)}`)})`;
};
const properties = {
  color: () => of(colors),
  "letter-spacing": () => of(lengths),
  "text-transform": () => of(["uppercase", "lowercase", "capitalize"]),
  "margin-left": () => of(lengths),
  "background-color": () => (r.next() < 0.3 ? `rgb(var(${r.pick(names)}), 4 5)` : of(colors)),
  order: () => of(["1", "2", "3"]),
};
const custom = () => r.pick([...colors, ...lengths, "1", "uppercase", "initial", "inherit", "", `var(${r.pick(names)})`, `var(${r.pick(names)}, red)`, "1px 2px", "9"]);
const declaration = () => {
  if (r.next() < 0.45) return `${r.pick(names)}: ${custom()}${maybe(0.05, () => " !important")}`;
  if (r.next() < 0.1) return `margin: ${r.pick(["3px", "inherit", "1px 2px", "var(--a) 2px"])}`;
  const p = r.pick(Object.keys(properties));
  return `${p}: ${properties[p]()}${maybe(0.08, () => " !important")}`;
};
const selector = () => r.pick([":root", "body", "div", ".a", ".b", ".c", "main .a", ".b > *", "*", "p", "main", ".a:hover", "#x"]);
const rule = () => `${selector()} { ${r.some(1, 3, declaration).join("; ")} }`;
const sheet = () =>
  r
    .some(1, 6, () => (r.next() < 0.15 ? `${r.pick(["@media print", "@media (min-width: 100px)", "@layer x", "@layer y"])} { ${rule()} }` : rule()))
    .join("\n");
const tags = ["div", "p", "b", "x-y", "section", "button", "a", "h1", "span", "em"];
const element = (depth) => {
  const tag = depth ? r.pick(["div", "section", "x-y"]) : r.pick(tags);
  const classes = r.some(0, 2, () => r.pick(["a", "b", "c"])).join(" ");
  const style = maybe(0.25, () => ` style="${r.some(1, 2, declaration).join(";")}"`);
  const inner = depth ? r.some(1, 2, () => element(depth - 1)).join("") : "x";
  return `<${tag} class="${classes}"${maybe(0.1, () => ' id="x"')}${style}>${inner}</${tag}>`;
};

const dir = `${root}target/tmp/value-${seed}/`;
rmSync(dir, { recursive: true, force: true });
mkdirSync(`${dir}css/in`, { recursive: true });
const pages = Array.from({ length: PAGES }, (_, i) => {
  const load = (n) => {
    const media = maybe(0.2, () => ` media="${r.pick(["print", "screen", "(min-width: 200px)"])}"`);
    if (r.next() < 0.4) return `<style${media}>\n${sheet()}\n</style>`;
    const name = `p${i}-${n}.css`;
    if (r.next() < 0.3) {
      writeFileSync(`${dir}css/in/${name}`, sheet());
      writeFileSync(`${dir}css/${name}`, `@import "in/${name}"${maybe(0.4, () => " layer(x)")};\n${sheet()}`);
    } else writeFileSync(`${dir}css/${name}`, sheet());
    return `<link rel="stylesheet" href="${r.pick(["", "./", "/"])}css/${name}"${media}>`;
  };
  const head = Array.from({ length: 1 + r.int(3) }, (_, n) => load(n)).join("\n");
  const html = `${maybe(0.9, () => "<!doctype html>\n")}<html>\n<head>\n${head}\n</head>\n<body>\n<main>${r.some(1, 2, () => element(2)).join("\n")}</main>\n</body>\n</html>`;
  writeFileSync(`${dir}p${i}.html`, html);
  return html;
});

const run = promisify(execFile);
const exe = `${root}target/release/ubis${process.platform === "win32" ? ".exe" : ""}`;
const asked = [...Object.keys(properties), "--a", "--c"];
const situation = ["--state", "none", "--media", "screen", "--media", "width: 800px", "--supports", "all"];

/** Asked once, because the pages are the same in every browser. */
let answers;
const ask = async (page, base) => {
  const jobs = [];
  for (let i = 0; i < PAGES; i++) {
    await page.goto(`${base}/p${i}.html`);
    const paths = await page.evaluate(() => {
      const path = (e) => {
        const up = [];
        for (let x = e; x.parentElement; x = x.parentElement) up.unshift(`:nth-child(${[...x.parentElement.children].indexOf(x) + 1})`);
        return ["html", ...up].join(" > ");
      };
      return [...document.querySelectorAll("main, main *")].map(path);
    });
    for (const path of paths.slice(-4)) for (const property of asked) jobs.push({ i, path, property });
  }
  await Promise.all(
    Array.from({ length: 8 }, async (_, w) => {
      for (let k = w; k < jobs.length; k += 8) {
        const { i, path, property } = jobs[k];
        const args = ["explain", "--html", `p${i}.html`, "--select", path, ...situation, "--property", property, "--format", "json"];
        Object.assign(jobs[k], JSON.parse((await run(exe, args, { cwd: dir })).stdout));
      }
    }),
  );
  return jobs;
};

for (const [name, engine] of Object.entries(engines))
  test(`values are what browsers have in ${name} (seed ${seed + 311})`, { timeout: 180_000 }, async (t) => {
    const server = await serve(dir);
    const browser = await engine.launch();
    try {
      const page = await browser.newPage({ viewport: { width: 800, height: 600 } });
      const jobs = await (answers ??= ask(page, server.base));
      const count = {};
      for (let i = 0; i < PAGES; i++) {
        await page.goto(`${server.base}/p${i}.html`);
        const mine = jobs.filter((j) => j.i === i);
        const real = await page.evaluate((mine) => {
          const same = (a, b) => a.replace(/\/\*\*\/|\s+/g, " ").trim() === b.replace(/\/\*\*\/|\s+/g, " ").trim();
          const read = (e, p) => getComputedStyle(e).getPropertyValue(p);
          const got = mine.map((m) => read(document.querySelector(m.path), m.property));
          // What each element has without any styles of the page.
          for (const e of document.querySelectorAll("style, link")) e.remove();
          for (const e of document.querySelectorAll("[style]")) e.removeAttribute("style");
          const probe = document.body.appendChild(document.createElement("x-z"));
          return mine.map((m, k) => {
            let want = null;
            if (m.value.kind === "default") {
              // Of this element, or of one around it that it inherits from.
              const name = (e) => e.localName + (e.id && `#${e.id}`) + e.className.split(" ").map((c) => c && `.${c}`).join("");
              let e = document.querySelector(m.path);
              while (e && name(e) !== m.value.default) e = e.parentElement;
              want = read(e, m.property);
            }
            else if (m.value.kind === "initial") {
              if (!m.property.startsWith("--")) {
                probe.style.setProperty(m.property, "initial");
                want = read(probe, m.property);
                probe.removeAttribute("style");
              } else want = "";
            } else if (m.value.text !== null && m.value.checked) {
              const written = m.value.from.property;
              if (m.property.startsWith("--")) want = m.value.text;
              else {
                probe.style.setProperty(written, m.value.text);
                want = read(probe, m.property);
                probe.removeAttribute("style");
              }
            }
            return { got: got[k], want, ok: want === null || same(got[k], want) };
          });
        }, mine);
        mine.forEach((m, k) => {
          const kind = m.value.checked ? m.value.kind : "unchecked";
          count[kind] = (count[kind] ?? 0) + 1;
          assert.ok(real[k].ok, `page ${i}, ${m.path}, ${m.property}: ${JSON.stringify(real[k])}\n${JSON.stringify(m.value, null, 1)}\n${dir}p${i}.html`);
        });
      }
      t.diagnostic(JSON.stringify(count));
      const all = Object.values(count).reduce((a, b) => a + b);
      assert.ok(count.open < all / 2 && count.inherited > all / 20 && count.set > all / 10, JSON.stringify(count));
    } finally {
      await browser.close();
      server.close();
    }
  });
