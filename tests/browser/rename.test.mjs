// `ubis rename` may not change a page, unless it says where it was not certain.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { engines, random, root, seed } from "./support.mjs";

const PAGES = 150;
const r = random(seed + 91);
const kinds = {
  ".": ["btn", "btn-lg", "btn-sm", "lg", "p-1.5", "é", "1x", "m:on"],
  "#": ["top", "btn", "x-1"],
  "--": ["--gap", "--gap-lg", "--btn", "--É"],
  "@": ["spin", "btn", "ease-x"],
};
const fresh = { ".": ["new", "n:1", "9z", "x-é", "a/b"], "#": ["new", "7"], "--": ["--new", "--9"], "@": ["turn", "x-y"] };
const cls = () => r.pick(kinds["."]);
const escape = (s) => s.replace(/^\d/, (d) => `\\3${d} `).replace(/[.:/]/g, "\\$&");
const colors = ["red", "tan", "blue", "green", "teal"];

const simple = () =>
  r.pick([...Array(8).fill(() => `.${escape(cls())}`), () => `#${r.pick(kinds["#"])}`, () => `:not(.${escape(cls())})`, () => `:is(.${escape(cls())}, p)`, () => `/* .btn */ p`, () => `[class~="${cls()}"]`, () => `[class^="btn-"]`, () => `[class*='tn']`, () => `[id=top]`])();
const selector = () => r.some(1, 2, simple).join(r.pick([" ", " > ", ", ", " ~ "]));
const value = () => r.pick([() => r.pick(colors), () => `var(${r.pick(kinds["--"])})`, () => `var( ${r.pick(kinds["--"])} , ${r.pick(colors)})`])();
const declaration = () =>
  r.pick([
    () => `color: ${value()}`,
    () => `background-color: ${value()}`,
    () => `${r.pick(kinds["--"])}: ${value()}`,
    () => `margin-top: ${r.int(9)}px`,
    () => `animation: ${r.pick(kinds["@"])} 9s paused`,
    () => `animation: ${r.pick(["9s", "'btn'", "var(--anim)"])} paused`,
    () => `--anim: 9s ${r.pick(kinds["@"])}`,
  ])();
const rule = () => `${selector()} { ${r.some(1, 3, declaration).join("; ")} ${r.next() < 0.2 ? `; &.${escape(cls())} { ${declaration()} }` : ""} }`;
const frames = () => `@keyframes ${r.pick(kinds["@"])} { from { opacity: 0.${1 + r.int(8)} } }`;
const sheet = () => r.some(4, 9, () => r.pick([rule, rule, rule, frames, () => `@media all { ${rule()} }`])()).join("\n");

const quote = (s) => r.pick([`"${s}"`, `'${s}'`]);
const element = () => {
  const names = r.some(0, 3, cls).join(r.pick([" ", "  ", "\n"]));
  const id = r.next() < 0.3 ? ` id=${r.pick(kinds["#"])}` : "";
  const style = r.next() < 0.2 ? ` style="${declaration().replaceAll('"', "'")}"` : "";
  const data = r.next() < 0.1 ? ` data-add="${cls()}"` : "";
  return `<div class="${names}"${id}${style}${data}>t${r.next() < 0.5 ? `<p class=${cls()}>t</p>` : ""}</div>`;
};
const statement = () =>
  r.pick([
    () => `all[${r.int(5)}]?.classList.${r.pick(["add", "toggle", "remove"])}(${quote(cls())}, ${quote(cls())});`,
    () => `for (const e of document.querySelectorAll(${quote(`.${r.pick(["btn", "btn-lg", "lg"])}`)})) e.style.marginLeft = "7px";`,
    () => `document.getElementById(${quote(r.pick(kinds["#"]))})?.style.setProperty(${quote(r.pick(kinds["--"]))}, "teal");`,
    () => `{ const size = "${r.pick(["lg", "sm"])}"; all[1]?.classList.add("btn-" + size); }`,
    () => `{ const size = "${r.pick(["lg", "sm"])}"; all[2]?.classList.add(\`btn-\${size}\`); }`,
    () => `{ const name = ${quote(cls())}; all[3]?.classList.add(name); }`,
    () => `for (const e of document.querySelectorAll("[data-add]")) e.classList.add(e.dataset.add);`,
  ])();
const page = () =>
  `<style>${r.next() < 0.3 ? rule() : ""}</style>\n${r.some(3, 7, element).join("\n")}\n<script>const all = document.querySelectorAll("div, p");\n${r.some(0, 3, statement).join("\n")}</script>\n`;

const dir = mkdtempSync(join(tmpdir(), "ubis-rename-"));
after(() => rmSync(dir, { recursive: true, force: true }));
const bin = `${root}target/release/ubis`;
const cases = [];
for (let i = 0; i < PAGES; i++) {
  const here = join(dir, `p${i}`);
  mkdirSync(here);
  const old = { css: sheet(), html: page() };
  for (const [kind, names] of Object.entries(kinds)) {
    const name = kind === "--" ? r.pick(names) : kind + r.pick(names);
    const to = r.pick(fresh[kind]);
    writeFileSync(join(here, "a.css"), old.css);
    writeFileSync(join(here, "x.html"), old.html);
    let said;
    try {
      const args = ["rename", name, to, "--allow-dirty", "--format", "json"];
      said = JSON.parse(execFileSync(bin, args, { cwd: here, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }));
    } catch (e) {
      // Only if nothing has this name.
      assert.match(String(e.stderr), /no stylesheet that was read has/, name);
      continue;
    }
    const read = (f) => readFileSync(join(here, f), "utf8");
    cases.push({ name, to, said, old, new: { css: read("a.css"), html: read("x.html") } });
  }
}

test("there is something to rename", (t) => {
  const certain = cases.filter((c) => !c.said.left.length);
  t.diagnostic(`${cases.length} names, ${certain.length} without doubts`);
  assert.ok(cases.length > PAGES && certain.length > PAGES / 2);
  assert.ok(cases.every((c) => c.said.changed.length && c.old.css + c.old.html !== c.new.css + c.new.html));
});

for (const [engine, launcher] of Object.entries(engines))
  test(`pages stay the same in ${engine} (seed ${seed})`, async (t) => {
    const browser = await launcher.launch();
    try {
      const tab = await browser.newPage();
      const look = async ({ css, html }) => {
        await tab.setContent(`<!doctype html><style>${css}</style>${html}`);
        return tab.evaluate(() =>
          [...document.querySelectorAll("div, p")]
            .map((e) => {
              const s = getComputedStyle(e);
              return [s.color, s.backgroundColor, s.marginTop, s.marginLeft, s.opacity].join("|");
            })
            .join("\n"),
        );
      };
      const known = new Map();
      let differ = 0;
      for (const c of cases) {
        if (!known.has(c.old)) known.set(c.old, await look(c.old));
        if (known.get(c.old) === (await look(c.new))) continue;
        differ++;
        assert.ok(c.said.left.length, `${c.name} to ${c.to}\n${c.old.css}\n${c.old.html}\nbecame\n${c.new.css}\n${c.new.html}`);
      }
      t.diagnostic(`${differ} pages changed, all of them with doubts`);
      assert.ok(differ > 0, "the comparison sees nothing");
    } finally {
      await browser.close();
    }
  });
