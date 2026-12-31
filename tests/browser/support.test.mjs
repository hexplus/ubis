// What `ubis check --browsers` says that one browser does not have: it is asked.
// Where Ubis says nothing about a word alone, the browser has to take it. That
// has exceptions: Ubis is silent where MDN contradicts what the browser says,
// which is often so for the WebKit of Playwright, as it is not all of Safari.
// The one for Linux also has what no Safari has yet, such as
// `font-variant-emoji`. There, that is no mistake if MDN says so.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { engines, random, root, seed, ubis } from "./support.mjs";

const r = random(seed + 31);
const data = readFileSync(`${root}crates/analysis/src/validity_data.rs`, "utf8");
const part = (name) => data.slice(data.indexOf(`pub static ${name}:`)).split("\n];")[0];
const lists = [...part("WORDS").matchAll(/^ {4}"(.*)",$/gm)].map((m) => m[1].split(" ").filter(Boolean));
const properties = [...part("PROPERTIES").matchAll(/^ {4}\("([a-z-]+)", \d+, \d+, (\d+)\)/gm)].map((m) => [m[1], lists[m[2]]]).filter(([n, words]) => !n.startsWith("-") && words.length);
const lacking = [...part("LACKS").matchAll(/^ {8}\("([a-z][a-z-]+)", \d+, "([^"]+)"/gm)].flatMap((m) => m[2].split(" ").map((w) => [m[1], w]));
const values = ["1px", "10%", "1cqw", "0", "red", "calc-size(auto, size)", "fit-content(2px)", "image(red)", "light-dark(red, blue)", "if(else: 1px)", "calc(1px * 2)", "circle(1px)"];
const word = () => (r.next() < 0.4 ? r.pick(lacking) : ((p) => [p[0], r.next() < 0.8 ? r.pick(p[1]) : r.pick(values)])(r.pick(properties)));
const seen = new Set();
while (seen.size < 6000) {
  const [name, value] = word();
  const more = r.next() < 0.3 ? ` ${r.pick([r.pick(values), word()[1]])}` : "";
  seen.add(`${name}: ${value}${more}`);
}
const declarations = [...seen];
const pseudos = ["PSEUDO_CLASSES", "PSEUDO_ELEMENTS"].flatMap((n, i) => [...part(n).split("\n")[0].matchAll(/"([a-z-]+)"/g)].map((m) => (i ? "::" : ":") + m[1]));
const selectors = pseudos.flatMap((p) => ["", "(a)", "(2)", "(select)", "(down)", "(*)", "(ltr)"].map((x) => p + x));

const dir = mkdtempSync(join(tmpdir(), "ubis-support-"));
writeFileSync(join(dir, "a.css"), [...declarations.map((d, i) => `.a${i} { ${d} }`), ...selectors.map((s, i) => `.b${i}${s} { top: 0 }`)].join("\n"));
const { diagnostics } = JSON.parse(ubis(["check", ".", "--browsers", "chromium,firefox,webkit", "--format", "json"], dir));
rmSync(dir, { recursive: true, force: true });
/** By line: what is said, and whether something else is wrong there. */
const said = new Map();
const wrong = new Set();
for (const d of diagnostics) for (const l of d.locations) if (d.code === "UB0015") said.set(l.line, `${said.get(l.line) ?? ""}${d.message}; `); else wrong.add(l.line);

test("there is something to compare", () => {
  console.log(`# ${said.size} of ${declarations.length + selectors.length} reported`);
  assert(said.size > 1000, String(said.size));
});

const { css, browsers } = createRequire(import.meta.url)("@mdn/browser-compat-data");
const released = (v) => ["current", "retired"].includes(browsers.safari.releases[v]?.status);
const unknownToSafari = (feature) => feature?.__compat && ![feature.__compat.support.safari].flat().some((s) => released(s.version_added) && !s.flags);
const notInSafari = (text) => {
  const [name, value] = text.split(": ");
  if (!value) return unknownToSafari(css.selectors[text.replace(/^:+|\(.*/g, "")]);
  const property = css.properties[name];
  return unknownToSafari(property) || value.split(" ").some((w) => unknownToSafari(property?.[w]));
};

const shown = { chromium: "Chromium", firefox: "Firefox", webkit: "WebKit" };
for (const [name, engine] of Object.entries(engines))
  test(`what ${name} does not have (seed ${seed})`, async () => {
    const browser = await engine.launch();
    const page = await browser.newPage();
    const taken = await page.evaluate(({ declarations, selectors }) => [...declarations.map((d) => CSS.supports(d)), ...selectors.map((s) => CSS.supports(`selector(a${s})`))], { declarations, selectors });
    await browser.close();
    const all = [...declarations, ...selectors];
    const reported = (i) => (said.get(i + 1) ?? "").includes(shown[name]);
    const ahead = (text) => name === "webkit" && process.platform === "linux" && notInSafari(text);
    assert.deepEqual(all.filter((text, i) => taken[i] && reported(i) && !ahead(text)), [], "reported, although the browser has it");
    // One word alone, which some browser takes.
    const single = (i) => i < declarations.length && !/[ (]/.test(all[i].split(": ")[1]) && !wrong.has(i + 1);
    const refused = all.filter((_, i) => single(i) && !taken[i]);
    const silent = all.filter((_, i) => single(i) && !taken[i] && !reported(i));
    console.log(`# ${name}: ${silent.length} of ${refused.length} not reported`);
    if (name !== "webkit") assert(silent.length < refused.length / 20, silent.join("\n"));
  });
