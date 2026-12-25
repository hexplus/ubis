// A class that does nothing, as `ubis check` says (UB5001), can be taken away in browsers without a change.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { engines, random, seed, ubis } from "./support.mjs";

const r = random(seed + 23);
/** Other names on each page, because `ubis check` reads all pages as one project. */
let names;
const cls = () => `.${r.pick(names)}`;
const some = (n, f) => (r.next() < n ? f() : "");
const px = () => `${1 + r.int(9)}px`;
const properties = [
  ["padding", px], ["padding", px], ["padding", px], ["padding", () => `${px()} ${px()}`], ["padding-left", px], ["padding-inline", px], ["padding-inline-start", px],
  ["margin", px], ["margin-top", px], ["border", () => `${px()} solid ${r.pick(["red", "tan"])}`], ["border-color", () => "blue"], ["border-width", px], ["border-top", () => "1px dotted"],
  ["color", () => r.pick(["red", "blue", "colr(red)", "var(--x)", "var(--none)", "inherit", "revert-layer"])], ["font", () => `${px()} serif`], ["font-size", px], ["line-height", px],
  ["--x", () => r.pick(["red", "tan"])], ["display", () => r.pick(["flex", "grid", "none", "block"])], ["inset", px], ["top", px], ["all", () => "unset"], ["background", () => "red"], ["background-color", () => r.pick(["tan", "4"])],
  // Some of these only one browser takes.
  ["width", px], ["width", () => r.pick(["stretch", "-moz-available", "-webkit-fill-available", "calc-size(auto, size)", "fit-content", "10cqi", "if(else: 1px)"])], ["display", () => r.pick(["flex", "grid", "grid-lanes", "inline grid-lanes", "flow-root"])], ["display", () => "flex"],
];
/** Few on each page, so that they meet. */
let used;
const declaration = () => {
  const [name, value] = r.pick(used);
  return `${name}: ${value()}${some(0.1, () => " !important")}`;
};
const body = () => `{ ${r.some(1, 2, declaration).join("; ")} }`;
const selector = () => r.pick([...Array(16).fill(cls), () => `p${cls()}`, () => cls() + cls(), () => `${cls()}:not(${cls()})`, () => `:is(${cls()}, ${cls()})`, () => `:where(${cls()})`, () => `div ${cls()}`, () => `${cls()} i`, () => `${cls()}::before`, () => `${cls()}, ${cls()}`, () => `[class*=${r.pick(names)}]`, () => `[class]${cls()}`, () => `${cls()}:first-child`, () => `${cls()}, ${cls()}${r.pick(["::before:hover", "::marker:focus", "::placeholder:hover", ":open", "::selection:window-inactive", ":focus-visible"])}`])();
const plain = () => `${selector()} ${body()}`;
const rule = () => r.pick([...Array(12).fill(plain), () => `@media (width ${r.pick(["<", ">"])} 600px) { ${plain()} }`, () => `@layer ${r.pick(["x", "y"])} { ${plain()} }`, () => `${cls()} { &:first-child ${body()} ${declaration()}; @media (width > 600px) ${body()} }`, () => `@supports (display: grid) { ${plain()} }`, () => `@scope (${r.pick(["div", cls()])}) { ${plain()} }`, () => `@scope (${cls()}) { ${declaration()}; ${plain()} }`])();
const list = () => [...new Set(r.some(2, 4, () => r.pick(names)))].join(" ");

const dir = mkdtempSync(join(tmpdir(), "ubis-effects-"));
after(() => rmSync(dir, { recursive: true, force: true }));
const pages = Array.from({ length: 2500 }, (_, i) => {
  names = ["a", "b", "c", "d", "e", "ab"].map((n) => `n${i}${n}`);
  const from = r.int(properties.length - 2);
  used = properties.slice(from, from + 2 + r.int(4));
  const lines = ["<!doctype html>", `<style>${r.some(3, 9, rule).join(" ")}</style>`, ...Array.from({ length: 4 }, () => `<div><p class="${list()}">x<i>y</i></p></div>`)];
  writeFileSync(join(dir, `p${i}.html`), lines.join("\n"));
  return lines;
});
const claims = JSON.parse(ubis(["check", ".", "--format", "json"], dir))
  .diagnostics.filter((d) => d.code === "UB5001")
  .flatMap((d) => {
    const { file } = d.locations[0];
    const name = /`(\w+)` does nothing/.exec(d.message)[1];
    const places = d.locations.filter((l) => !l.label || l.label === "here too");
    return places.map((l) => ({ page: Number(/\d+/.exec(file)[0]), line: l.line, name, message: d.message }));
  });

test("there is something to compare", () => {
  console.log(`# ${claims.length} classes without effect`);
  assert(claims.length > 200, String(claims.length));
});

for (const [engine, type] of Object.entries(engines))
  test(`classes without effect (${engine}, seed ${seed})`, { timeout: 90_000 }, async () => {
    const browser = await type.launch();
    try {
      const page = await browser.newPage();
      for (const width of [400, 800]) {
        await page.setViewportSize({ width, height: 600 });
        for (const { page: i, line, name, message } of claims) {
          const html = pages[i].join("\n");
          await page.setContent(html);
          const changed = await page.evaluate(
            ({ at, name }) => {
              const p = document.querySelectorAll("p")[at];
              const read = () => {
                const of = (e, part) => [...getComputedStyle(e, part)].map((n) => `${n}: ${getComputedStyle(e, part).getPropertyValue(n)}`);
                return [...of(p), ...["color", "background-color", "padding", "display"].map((n) => `::before ${n}: ${getComputedStyle(p, "::before").getPropertyValue(n)}`), ...of(p.firstElementChild), `--x: ${getComputedStyle(p).getPropertyValue("--x")}`];
              };
              const had = read();
              p.classList.remove(name);
              const has = read();
              return had.filter((x, k) => x !== has[k]).join("; ");
            },
            { at: line - 3, name },
          );
          assert.equal(changed, "", `${message} at ${width}px, line ${line} of\n${html}`);
        }
      }
    } finally {
      await browser.close();
    }
  });
