// Generates crates/analysis/src/inherit_data.rs by asking real browsers which
// properties an element takes from its parent, and which of those the style
// sheet of the browser sets on some elements. Where browsers differ, or no
// value shows it, a property is listed as unsure.
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(new URL("../tests/browser/package.json", import.meta.url));
const { chromium, firefox, webkit } = require("playwright");

const webref = readFileSync(require.resolve("@webref/css/css.json"), "utf8");
const words = [...new Set(webref.toLowerCase().match(/[a-z](?:[a-z0-9-]*[a-z0-9])?/g).filter((w) => w.length < 30))];
const values = ["7px", "3", "900", "13%", "2s", "9deg", "rgb(1, 2, 3)", '"q"', "url(#q)", "7px 9px", "0 0 3px red", ...words];
const tags =
  "a abbr acronym address article aside audio b bdi bdo big blockquote body br button canvas caption center cite code col colgroup data datalist dd del details dfn dialog dir div dl dt em embed fieldset figcaption figure font footer form h1 h2 h3 h4 h5 h6 head header hgroup hr html i iframe img input ins kbd label legend li link listing main map mark marquee menu meta meter nav nobr noscript object ol optgroup option output p picture plaintext pre progress q rb rp rt rtc ruby s samp script search section select slot small source span strike strong style sub summary sup table tbody td template textarea tfoot th thead time title tr track tt u ul var video wbr xmp".split(" ");

const probe = ({ values, tags }) => {
  document.body.innerHTML = "<style>x-y { border-style: solid; outline-style: solid; column-rule-style: solid }</style><style>.block, .block > * { display: block }</style><x-y><x-y></x-y></x-y>";
  const style = document.body.firstChild;
  const parent = document.body.lastChild;
  const child = parent.firstChild;
  const names = new Set();
  for (const key in child.style) {
    if (typeof child.style[key] !== "string" || key === "cssText") continue;
    const n = key === "cssFloat" ? "float" : key.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
    names.add(/^(webkit|moz|ms)-/.test(n) ? "-" + n : n);
  }
  const read = (e, p) => getComputedStyle(e).getPropertyValue(p);
  const as = (e, p, v) => {
    e.style.setProperty(p, v);
    const got = read(e, p);
    e.style.removeProperty(p);
    return got;
  };
  const kinds = {};
  const shown = {};
  for (const p of names) {
    if (p === "all" || !CSS.supports(p, "initial")) continue;
    const said = new Set();
    // Without a style, the width of a border is always 0.
    style.disabled = !/(border|outline|rule).*-width$/.test(p);
    parent.className = p === "display" ? "" : "block";
    let tried = 0;
    for (const v of values) {
      if (!CSS.supports(p, v)) continue;
      if (tried++ > 40) break;
      parent.style.setProperty(p, v);
      const [plain, inherited, initial] = [read(child, p), as(child, p, "inherit"), as(child, p, "initial")];
      if (inherited !== initial) {
        if (plain === inherited) {
          said.add("yes");
          (shown[p] ??= []).push(v);
        } else said.add(plain === initial ? "no" : "?");
      }
      parent.style.removeProperty(p);
      if (said.size > 1 || (shown[p]?.length ?? 0) > 1 || said.has("no")) break;
    }
    parent.removeAttribute("style");
    kinds[p] = said.size === 1 ? [...said][0] : "?";
  }
  // What the browser's own styles do to an element in a parent.
  const own = {};
  const variants = tags.flatMap((t) =>
    t === "input" ? ["text", "checkbox", "button", "submit", "file", "range", "search", "color", "image", "hidden", "date"].map((type) => [t, { type }]) : t === "a" ? [[t, {}], [t, { href: "#" }]] : [[t, {}]],
  );
  for (const [t, attrs] of variants) {
    const e = document.createElement(t);
    for (const a in attrs) e.setAttribute(a, attrs[a]);
    parent.replaceChildren(e);
    for (const p in shown)
      for (const v of shown[p]) {
        parent.style.setProperty(p, v);
        if (read(e, p) !== as(e, p, "inherit")) (own[t] ??= []).push(p);
        parent.style.removeProperty(p);
      }
    e.remove();
  }
  return { kinds, own };
};

const results = await Promise.all(
  [chromium, firefox, webkit].map(async (type) => {
    const browser = await type.launch();
    const page = await browser.newPage();
    await page.setContent("<!doctype html><body></body>");
    const data = await page.evaluate(probe, { values, tags });
    const label = `${type.name()} ${browser.version()}`;
    await browser.close();
    return { label, ...data };
  }),
);

const names = [...new Set(results.flatMap((r) => Object.keys(r.kinds)))].sort();
const kind = (p) => {
  const said = [...new Set(results.map((r) => r.kinds[p]).filter(Boolean))];
  return said.length === 1 ? said[0] : "?";
};
const lists = { yes: [], no: [], "?": [] };
for (const p of names) lists[kind(p)].push(p);
const own = tags
  .map((t) => [t, [...new Set(results.flatMap((r) => r.own[t] ?? []))].filter((p) => kind(p) === "yes").sort()])
  .filter(([, l]) => l.length)
  .sort(([a], [b]) => (a < b ? -1 : 1));

const wrap = (list) => {
  const lines = [""];
  for (const n of list) {
    if (lines.at(-1).length + n.length > 90) lines.push("");
    lines[lines.length - 1] += `"${n}", `;
  }
  return lines.map((l) => `    ${l.trimEnd()}\n`).join("");
};
const text = `// @generated by tools/gen-inheritance.mjs. Do not edit.
// Sources: ${results.map((r) => r.label).join(", ")}.

/// Properties that an element takes from its parent.
#[rustfmt::skip]
pub static INHERITED: &[&str] = &[
${wrap(lists.yes)}];

/// Properties of which that is not known, or not the same in every browser.
#[rustfmt::skip]
pub static UNSURE: &[&str] = &[
${wrap(lists["?"])}];

/// Those of [\`INHERITED\`] that the style sheet of a browser sets on an element.
#[rustfmt::skip]
pub static OWN: &[(&str, &str)] = &[
${own.map(([t, l]) => `    ("${t}", "${l.join(" ")}"),\n`).join("")}];
`;
writeFileSync(new URL("../crates/analysis/src/inherit_data.rs", import.meta.url), text);
console.log(Object.entries(lists).map(([k, l]) => `${k}: ${l.length}`).join(", "), `own: ${own.length}`);
