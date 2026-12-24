// What attributes, text, imports and custom properties decide in `explain` must be so in browsers.
import assert from "node:assert/strict";
import { test } from "node:test";
import { engines, oracle, random, seed } from "./support.mjs";

const r = random(seed + 7);
const some = (n, f) => (r.next() < n ? f() : "");
const each = (name, f) => {
  for (const [engine, type] of Object.entries(engines))
    test(`${name} (${engine}, seed ${seed})`, { timeout: 90_000 }, async () => {
      const browser = await type.launch();
      try {
        await f(await browser.newPage(), engine);
      } finally {
        await browser.close();
      }
    });
};

// --- states, language and direction ----------------------------------------
const types = "hidden text search tel url email password date month week time datetime-local number range color checkbox radio file submit image reset button bogus TEXT CheckBox".split(" ");
const langs = ["en", "EN", "en-US", "de-Latn-DE", "de-1996", "x-foo", "", "en_US", "zh-Hant-TW", "en-x-a-US"];
const dirs = ["ltr", "rtl", "auto", "auto", "RTL", "foo", ""];
const words = ["a", "א", "ب", "1 ", " ", "", "", "«é", "1א", "&nbsp;ש", "&eacute;", "“ж”", "字", "؟", "&amp;", "a &lt; ب", "+-€", "ա", "<!-- a -->"];
const common = () =>
  some(0.2, () => ` lang="${r.pick(langs)}"`) + some(0.25, () => ` dir="${r.pick(dirs)}"`) + some(0.1, () => ` contenteditable${r.pick(["", "=true", "=false", "=plaintext-only", "=foo"])}`) + some(0.1, () => " id=x") + some(0.05, () => " popover");
const form = () =>
  ["required", "readonly", "disabled", "checked", "placeholder", "placeholder=x", "value=a", "value=2", 'value=""', "min=1", "max=3", "pattern=b", "maxlength=1", "open", "selected", "href", 'href="#x"'].filter(() => r.next() < 0.14).map((a) => ` ${a}`).join("");
const text = () => r.pick(words);
function element(depth, inside) {
  const tag = r.pick(depth ? ["div", "p-p", "fieldset", "bdi", "section", "span", "details", "dialog", "form", "a", "button", "svg", "ul"] : ["input", "input", "input", "textarea", "select", "progress", "a", "button", "bdi", "i", "output", "br"]);
  if ((tag === "form" || tag === "a" || tag === "button" || tag === "dialog") && inside.includes(tag)) return text();
  if (tag === "input") return `<input${some(0.85, () => ` type="${r.pick(types)}"`)}${common()}${form()}>`;
  const open = `<${tag}${common()}${form()}>`;
  if (tag === "br") return open;
  if (tag === "textarea") return `${open}${r.pick(["", "a", "א"])}</textarea>`;
  if (tag === "select") return `${open}<option${form()}>a</option><optgroup${form()}><option${form()}>א</option></optgroup></select>`;
  if (tag === "svg") return `${open}<g${common()}><a${form()}>${text()}</a></g></svg>`;
  if (!depth) return `${open}${text()}</${tag}>`;
  return `${open}${r.some(0, 3, () => text() + element(depth - 1, [...inside, tag])).join("")}${text()}</${tag}>`;
}
const documents = Array.from({ length: 1500 }, () => `<!doctype html><html${some(0.5, () => ` lang="${r.pick(langs)}"`)}${some(0.3, () => ` dir="${r.pick(dirs)}"`)}><head></head><body${common()}>${r.some(1, 3, () => element(1 + r.int(3), [])).join("")}</body></html>`);
const selectors = [
  ..."required optional read-only read-write placeholder-shown checked indeterminate default valid invalid user-valid user-invalid in-range out-of-range any-link link visited defined open popover-open target enabled disabled".split(" ").map((s) => `:${s}`),
  ...["en", "EN", "en-US", "de", "de-DE", "de-Latn", "x", "fr", "zh-TW", "zh-Hant", "US"].map((l) => `:lang(${l})`),
  ":dir(ltr)", ":dir(rtl)", ":dir( RTL )", ":not(:dir(ltr))",
];
const answers = oracle(documents.map((page) => ({ page, ask: selectors, lang: "" })));
const read = documents.flatMap((html, i) => (answers[i].matches ? [{ html, matches: answers[i].matches }] : []));

test("most documents can be read, and most states are decided", () => {
  assert(read.length > documents.length / 2, `${read.length} of ${documents.length}`);
  const part = (list) => list.filter((x) => x !== "unknown").length / list.length;
  const of = (s) => part(read.flatMap((d) => d.matches[selectors.indexOf(s)]));
  const shares = Object.fromEntries(selectors.map((s) => [s, Number(of(s).toFixed(2))]));
  console.log(`# ${JSON.stringify(shares)}`);
  for (const s of [":required", ":optional", ":any-link", ":open", ":lang(en)", ":dir(rtl)", ":read-only", ":valid"]) assert(shares[s] > 0.5, `${s}: ${shares[s]}`);
});

each("states, language and direction", async (page) => {
  await page.setContent("<!doctype html>");
  const wrong = await page.evaluate(
    ({ read, selectors }) => {
      const out = [];
      for (const { html, matches } of read) {
        // Into the page itself: a document without a window has no states.
        const doc = new DOMParser().parseFromString(html, "text/html");
        // Collected before that, because Firefox adds a `<br>` to what can be edited.
        const all = [...doc.querySelectorAll("*")];
        document.replaceChild(document.adoptNode(doc.documentElement), document.documentElement);
        for (const [s, selector] of selectors.entries())
          for (const [i, e] of all.entries()) {
            const said = matches[s][i];
            if (said !== "unknown" && e.matches(selector) !== (said === "yes")) out.push(`${selector} for element ${i} (${e.localName} in ${e.parentElement?.outerHTML.slice(0, 300)}): ubis says ${said}\n${html}`);
            if (out.length) return out;
          }
      }
      return out;
    },
    { read, selectors },
  );
  assert.equal(wrong[0], undefined);
});

// --- imports ---------------------------------------------------------------
const media = ["", "", "", "screen", "print", "(width > 500px)", "(width < 500px)", "not print", "screen, print"];
const supports = ["", "", "", "supports(display: grid)", "supports(display: nope)", "supports(not (display: nope))"];
const layers = ["", "", "layer", "layer(one)", "layer(two)", "layer(one.in)", "LAYER( two )", "layer()"];
let count = 0;
const rule = () => `${r.pick([".a", "p", ".a", "p.a", ".b", ":where(.a)"])} { ${r.pick(["order", "z-index"])}: ${++count}${some(0.15, () => " !important")} }`;
const block = () => r.pick([rule, rule, () => `@layer ${r.pick(["one", "two", "one.in", "three"])} { ${rule()} }`, () => `@media ${r.pick(["print", "screen"])} { @layer ${r.pick(["one", "three"])} { ${rule()} } }`])();
const before = () => r.pick(["", "", "", '@charset "utf-8";', "@layer two, one;", "@layer three;", "@layer one {}", ".x {}", "@media print {}", ".x:hover {}", "@supports (display: grid) {}", "@namespace url(x);", "@foo x;", ":nope {}", "@font-face {}", "}"]);
const names = ["a.css", "b.css", "c.css", "d.css"];
const sites = Array.from({ length: 300 }, () => {
  const sheet = (own) => {
    const target = () => (own === "" ? "a.css" : r.pick([...names, "missing.css"]));
    const imports = r.some(own === "" ? 1 : 0, 2, () => `${before()} @import ${r.pick(['"U"', "url(U)", "url('U')"]).replace("U", target())} ${r.pick(layers)} ${r.pick(supports)} ${r.pick(media)}${some(0.03, () => " {}")};`);
    return `${imports.join("\n")}\n${r.some(0, 2, block).join("\n")}`;
  };
  return Object.fromEntries([["main.css", sheet("")], ...names.map((n) => [n, sheet(n)])]);
});
const body = "<!doctype html><html><head></head><body><p class=a></p></body></html>";
const asked = { page: body, select: "p", roots: ["main.css"], properties: ["order", "z-index"], media: ["screen", "width: 800px", "height: 600px"], supports: ["display: grid", "not display: nope"] };
const explained = oracle(sites.map((files) => ({ ...asked, files })));

/** Is the value in the browser one that was said to be possible? */
const holds = ({ answer, values, certain }, real, none) => {
  if (answer === "wins") return real === values[0];
  if (answer === "unset") return real === none;
  return answer === "undecided" || values.includes(real) || (!certain && real === none);
};

test("most imports get one answer", () => {
  const tally = {};
  for (const a of explained.flat()) tally[a.answer] = (tally[a.answer] ?? 0) + 1;
  console.log(`# ${JSON.stringify(tally)}`);
  assert((tally.wins ?? 0) + (tally.unset ?? 0) > explained.length * 2 * 0.7, JSON.stringify(tally));
});

each("imports", async (page) => {
  await page.setViewportSize({ width: 800, height: 600 });
  let files = {};
  await page.route("http://ubis.test/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    const css = files[path.slice(path.lastIndexOf("/") + 1)];
    if (path.endsWith("/")) return route.fulfill({ contentType: "text/html", body: "<!doctype html>" });
    return css === undefined ? route.fulfill({ status: 404, body: "" }) : route.fulfill({ contentType: "text/css", body: css });
  });
  for (const [i, site] of sites.entries()) {
    files = site;
    // One address for each, so that nothing comes from a cache.
    await page.goto(`http://ubis.test/${i}/`);
    const real = await page.evaluate(async () => {
      document.body.innerHTML = "<p class=a></p>";
      const link = Object.assign(document.createElement("link"), { rel: "stylesheet", href: "main.css" });
      await new Promise((done) => ((link.onload = link.onerror = done), document.head.append(link)));
      const s = getComputedStyle(document.querySelector("p"));
      return [s.order, s.zIndex];
    });
    for (const [k, none] of ["0", "auto"].entries())
      assert(holds(explained[i][k], real[k], none), `${asked.properties[k]} is ${real[k]}, ubis: ${JSON.stringify(explained[i][k])}\n${JSON.stringify(site, null, 1)}`);
  }
});

// --- style queries ---------------------------------------------------------
const values = ["a", "b", "1px", "1.0px", "A", "a b", "'q'", "inherit", "initial", "var(--y)", ""];
const query = () => {
  const one = () => `style(--${r.pick("xyz")}${some(0.8, () => `: ${r.pick(values)}`)})`;
  return r.pick([one, one, one, () => `not ${one()}`, () => `${one()} and ${one()}`, () => `${one()} or ${one()}`, () => `(${one()})`, () => `style((--x: ${r.pick(values)}) or (not (--y: ${r.pick(values)})))`, () => `${one()} and (width > 1px)`, () => `other ${one()}`])();
};
const styled = Array.from({ length: 800 }, () => {
  const set = () => r.some(0, 2, () => `--${r.pick("xyz")}: ${r.pick(values)};`).join(" ");
  const css = `${some(0.1, () => '@property --x { syntax: "<length>"; inherits: true; initial-value: 0 }')} html { ${some(0.4, set)} } .one { ${set()} } .two { ${set()} } ${some(0.3, () => `@container ${query()} { .two { ${set()} } }`)} ${r.some(1, 3, () => `@container ${query()} { .a { order: ${++count} } }`).join(" ")}`;
  return { css, page: `<!doctype html><html><head></head><body><div class=one><div class=two${some(0.1, () => ' style="--x: a"')}><p class=a></p></div></div></body></html>` };
});
const found = oracle(styled.map(({ css, page }) => ({ page, select: "p", roots: ["a"], files: { a: css }, properties: ["order"] })));

test("many style queries are worked out from the page", () => {
  const sure = found.filter(([a]) => a.answer === "wins" || a.answer === "unset").length;
  console.log(`# ${sure} of ${found.length}`);
  assert(sure > found.length / 4, `${sure} of ${found.length}`);
});

each("style queries", async (page) => {
  for (const [i, { css, page: html }] of styled.entries()) {
    await page.setContent(html.replace("<head>", `<head><style>${css}</style>`));
    const real = await page.evaluate(() => getComputedStyle(document.querySelector("p")).order);
    assert(holds(found[i][0], real, "0"), `order is ${real}, ubis: ${JSON.stringify(found[i][0])}\n${css}\n${html}`);
  }
});
