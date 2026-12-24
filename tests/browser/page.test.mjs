// HTML that `explain --html` accepts must become the same elements in browsers.
import assert from "node:assert/strict";
import { test } from "node:test";
import { engines, oracle, random, seed } from "./support.mjs";

const r = random();
const flow = "a abbr address article aside b big blockquote button center code custom-element datalist dd details dialog div dl dt em fieldset figcaption figure footer form h1 h2 header hgroup i label legend li main mark menu nav nobr object ol p pre rb rp rt rtc ruby s search section slot small span strong summary svg math textarea title ul video br hr img input wbr iframe select table template".split(" ");
const parts = {
  table: "caption colgroup thead tbody tfoot script".split(" "),
  colgroup: ["col"], thead: ["tr"], tbody: ["tr", "template"], tfoot: ["tr"], tr: ["td", "th"],
  select: ["option", "optgroup", "hr"], optgroup: ["option"], datalist: ["option"], ruby: ["rb", "rt", "rp"],
  ul: ["li"], ol: ["li"], menu: ["li"], dl: ["dt", "dd", "div"], svg: ["g", "path", "foreignObject", "title", "desc", "a", "linearGradient", "style"], g: ["circle", "g", "text"],
  math: ["mi", "mrow", "annotation-xml"], mrow: ["mi", "mo"],
};
const anything = [...new Set([...flow, ...Object.values(parts).flat()])];
const empty = new Set("br hr img input wbr col".split(" "));
const raw = new Set("script style textarea title iframe".split(" "));
const attrs = () =>
  r.some(0, 2, () => r.pick([" id=x", ' class="a  b"', " HIDDEN", " data-a='<b>'", ' title="a &amp; &#98; & c"', " href=/?a&b=1", ' alt="&eacute;"', " viewBox='0 0 1 1'", ' id="y"', ' value = "1"'])).join("");
const text = () => r.pick(["", "", "", " ", "x", "\n", "a < b", "<!-- <p> -->", "é"]);
function element(tag, depth) {
  if (empty.has(tag)) return `<${tag}${attrs()}>`;
  if (raw.has(tag)) return `<${tag}${attrs()}>${r.pick(["", "a", "\n", "\n<b>", "<i></i>", "</b>"])}</${tag}>`;
  if (tag === "circle" || tag === "path") return `<${tag}${attrs()}/>`;
  const next = () => element(r.next() < 0.85 ? r.pick(parts[tag] ?? flow) : r.next() < 0.8 ? r.pick(flow) : r.pick(anything), depth - 1);
  const inner = depth > 0 ? r.some(0, 3, () => (["table", "tbody", "tr", "colgroup", "thead", "tfoot"].includes(tag) ? "" : text()) + next()).join("") : text();
  return `<${tag}${attrs()}>${inner}</${tag}>`;
}
const pages = Array.from({ length: 6000 }, () => {
  const head = r.pick(["", "<head></head>", "<head>\n<title>x</title><meta charset=utf-8></head>\n"]);
  return `<!doctype html>\n<html lang=en>\n${head}<body>${r.some(1, 3, () => text() + element(r.pick(flow), 1 + r.int(3))).join("")}</body>\n</html>\n`;
});
const answers = oracle(pages.map((html) => ({ html })));
const read = pages.flatMap((html, i) => (answers[i].elements ? [{ html, elements: answers[i].elements }] : []));

test("the generator makes both kinds", () => {
  assert(read.length > pages.length / 5 && read.length < pages.length * 0.9, `${read.length} of ${pages.length}`);
});

for (const [name, engine] of Object.entries(engines))
  test(`what is read is what ${name} makes of it (seed ${seed})`, { timeout: 90_000 }, async () => {
    const browser = await engine.launch();
    try {
      const page = await browser.newPage();
      const wrong = await page.evaluate((read) => {
        const parser = new DOMParser();
        const line = (depth, tag, attrs, text) => JSON.stringify([depth, tag, attrs, text]);
        for (const { html, elements } of read) {
          const all = [...parser.parseFromString(html, "text/html").querySelectorAll("*")];
          const real = all.map((e, i) => {
            let depth = 0;
            for (let p = e.parentElement; p; p = p.parentElement) depth++;
            const [, , , unclear, text] = elements[i] ?? [0, 0, 0, [], null];
            const attrs = [...e.attributes].map((a) => [a.name, unclear.includes(a.name) ? "" : a.value]);
            const has = [...e.childNodes].some((n) => n.nodeType === 3 && n.data);
            return line(depth, e.localName, attrs, text === null ? null : has);
          });
          const mine = elements.map(([depth, tag, attrs, , text]) => line(depth, tag, attrs, text));
          const at = real.findIndex((x, i) => x !== mine[i]);
          if (at >= 0 || real.length !== mine.length) return `${html}\nbrowser: ${real[at]}\nubis:    ${mine[at]}`;
        }
      }, read);
      assert.equal(wrong, undefined);
      // Only where scripts run.
      await page.setContent("<body><noscript><i></i></noscript>");
      assert.equal(await page.locator("noscript").evaluate((e) => e.children.length), 0);
    } finally {
      await browser.close();
    }
  });
