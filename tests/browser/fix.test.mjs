// `ubis fix` may not change a page, unless asked for suggestions; and its diff
// is what it does.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { engines, random, root, seed } from "./support.mjs";

const PAGES = 250;
const r = random(seed + 77);
const values = {
  color: ["red", "tan", "nope", "inherit"],
  margin: ["0", "3px", "1px 2px", "4"],
  "margin-left": ["5px", "0"],
  "border-top": ["1px solid red", "0", "2px dashed"],
  "--v": ["green", "tan"],
  "background-color": ["var(--v)", "blue"],
  colr: ["red"],
  widht: ["10px"],
};
const declaration = () => {
  const p = r.pick(Object.keys(values));
  return `${p}: ${r.pick(values[p])}${r.pick(["", "", "", " !important", " !importnat"])}`;
};
const comment = () => r.pick(["", "", "", "/* ubis-ignore UB0004: x */", "/* why */"]);
const selector = () => r.pick([".a", ".b", ".c", ".a, .b", ".a.b", "p", ".c > .a", ".a::before"]);
const rule = () => {
  const nl = r.pick(["\n  ", " ", ""]);
  const body = r.some(0, 5, () => comment() + nl + declaration());
  const nested = r.next() < 0.1 ? ";&.c{color:tan;color:tan}" : "";
  return `${comment()}${selector()} {${body.join(";")}${nested}${r.pick([";\n", "", " "])}}`;
};
const block = () => `${r.pick(["@media screen", "@layer p", "@layer q", "@media (min-width: 9)"])} {\n${r.some(1, 4, rule).join("\n")}\n}`;
const debris = ["{", "}", ")", ";", ":", '"', "/*", "*/", "&", "@x;", "@import 'x';", "\\"];
const sheet = () => {
  let css = r.some(3, 9, () => (r.next() < 0.2 ? block() : rule())).join(r.pick(["\n", "\r\n", " "]));
  if (r.next() < 0.2) {
    const at = r.int(css.length + 1);
    css = css.slice(0, at) + r.pick(debris) + css.slice(at);
  }
  return css;
};

const dir = mkdtempSync(join(tmpdir(), "ubis-fix-"));
process.on("exit", () => rmSync(dir, { recursive: true, force: true }));
const git = (...args) => execFileSync("git", ["-c", "core.autocrlf=false", ...args], { cwd: dir, encoding: "utf8" });
const bin = `${root}target/release/ubis`;
const ubis = (...args) =>
  JSON.parse(execFileSync(bin, ["fix", "--format", "json", ...args], { cwd: dir, encoding: "utf8", maxBuffer: 1 << 28 }));

const names = Array.from({ length: PAGES }, (_, i) => `s${i}.${i % 3 ? "css" : "html"}`);
const before = names.map((n) => (n.endsWith(".css") ? sheet() : `<style>${sheet()}</style>\n<p class="a">\n`));
names.forEach((n, i) => writeFileSync(join(dir, n), before[i]));
git("init", "-q");
git("add", ".");
git("-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-qm", "x");
const read = () => names.map((n) => readFileSync(join(dir, n), "utf8"));

/** Runs it for each file alone, so that they do not count as one page. */
const run = (...args) => names.map((n) => ubis(n, ...args));
/** Checks that the diffs of a dry run lead to the same files. */
function corrected(...args) {
  const planned = run("--dry-run", ...args);
  assert.deepEqual(read(), before);
  const patch = join(dir, "all.patch");
  writeFileSync(patch, planned.flatMap((p) => p.files.map((f) => f.diff)).join(""));
  git("apply", "--whitespace=nowarn", "all.patch");
  rmSync(patch);
  const patched = read();
  git("checkout", "-q", "--", ".");
  const made = run(...args);
  const after = read();
  git("checkout", "-q", "--", ".");
  assert.deepEqual(patched, after);
  return { made, after };
}
const safe = corrected();
const all = corrected("--suggested");

test("there is something to correct", (t) => {
  const n = (list) => list.reduce((n, p) => n + p.corrected.length, 0);
  t.diagnostic(`${n(safe.made)} safe corrections, ${n(all.made)} with suggestions`);
  assert.ok(n(safe.made) > PAGES / 2);
  assert.ok(n(all.made) > 2 * n(safe.made));
  assert.ok(safe.made.every((p) => p.corrected.every((c) => c.fix.kind === "safe")));
});

test("nothing gets worse", () => {
  for (const { made } of [safe, all])
    for (const p of made.filter((p) => p.corrected.length))
      assert.ok(p.after.warnings < p.before.warnings, JSON.stringify(p));
});

test("a second run finds nothing more to do", () => {
  names.forEach((n, i) => writeFileSync(join(dir, n), safe.after[i]));
  const again = run("--dry-run");
  git("checkout", "-q", "--", ".");
  assert.deepEqual(again.filter((p) => p.files.length).map((p) => p.files[0].diff), []);
});

async function differing(engine, pairs) {
  const browser = await engine.launch();
  try {
    const page = await browser.newPage();
    await page.setContent(
      `<main>${["", "a", "b", "c", "a b", "a c", "b c", "a b c"]
        .map((c) => `<div class="${c}"><p class="a">t</p><p class="${c}">t</p></div>`)
        .join("")}</main>`,
    );
    return await page.evaluate((pairs) => {
      const style = document.head.appendChild(document.createElement("style"));
      const watch = ["color", "margin-top", "margin-left", "margin-right", "border-top-width", "border-top-style",
        "border-top-color", "--v", "background-color", "width"];
      const nodes = [...document.querySelectorAll("main *")];
      const look = (css) => {
        style.textContent = css;
        return nodes
          .flatMap((e) => [getComputedStyle(e), getComputedStyle(e, "::before")])
          .map((s) => watch.map((p) => s.getPropertyValue(p)).join("|"))
          .join("\n");
      };
      return pairs.flatMap(([a, b], i) => (look(a) === look(b) ? [] : [i]));
    }, pairs);
  } finally {
    await browser.close();
  }
}
const css = (text) => text.replace(/^<style>([^]*)<\/style>[^]*$/, "$1");

for (const [name, engine] of Object.entries(engines))
  test(`safe corrections change nothing in ${name} (seed ${seed + 77})`, async (t) => {
    const bad = await differing(engine, before.map((b, i) => [css(b), css(safe.after[i])]));
    assert.deepEqual(bad.map((i) => [names[i], before[i], safe.after[i]]), []);
    // The comparison does see what suggestions change.
    const seen = await differing(engine, before.map((b, i) => [css(b), css(all.after[i])]));
    t.diagnostic(`suggestions change ${seen.length} of ${PAGES} pages`);
    assert.ok(seen.length > PAGES / 10);
  });
