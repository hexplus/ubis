// The playground, as it is published, in every engine.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { deflateRawSync } from "node:zlib";
import { engines, open, root, serve } from "./support.mjs";

execFileSync(process.execPath, [join(root, "tools/build-playground.mjs")], { stdio: "pipe" });
const dist = join(root, "playground/dist");
const { ask } = await import(pathToFileURL(join(dist, "ubis.js")).href);
const { examples } = await import(pathToFileURL(join(dist, "examples.js")).href);
const program = new WebAssembly.Module(readFileSync(join(dist, "ubis.wasm")));
const { base, close } = await serve(dist);
test.after(close);

/** What the examples should say, and what a browser makes of it. */
const expected = [
  ["padding: 12px 24px wins.", "12px 24px"],
  ["color: black wins.", "rgb(0, 0, 0)"],
  ["font-size: 20px wins.", "20px"],
  ["background-color: var(--danger) wins.", "rgb(179, 38, 30)"],
  ["padding: 4px wins.", "4px"],
];

test("large and broken input gets an answer", () => {
  const deep = (open, close, n) => open.repeat(n) + close.repeat(n);
  const inputs = [
    { styles: deep("a{", "}", 50_000), html: "<p>x</p>" },
    { styles: `a{b:${deep("(", ")", 50_000)}}`, html: "<p>x</p>" },
    { styles: `${deep(":is(", ")", 50_000)}{top:0}`, html: "<p>x</p>" },
    { styles: `@recipe a { ${deep("&:hover{", "}", 50_000)} }`, html: "<p>x</p>" },
    { styles: "p{top:0}", html: `${deep("<div>", "</div>", 50_000)}<p>x</p>` },
    { styles: "p{top:0}\n".repeat(10_000), html: "<p>x</p>" },
    { styles: '@recipe a { "', html: "<p" },
  ];
  for (const q of inputs) {
    const start = Date.now();
    const a = ask(program, { ...q, select: "p", property: "top" });
    assert.ok(Array.isArray(a.findings));
    // The page gives up after five seconds.
    assert.ok(Date.now() - start < 4000, `${q.styles.slice(0, 20)}: ${Date.now() - start} ms`);
  }
});

const link = (saved) => `${base}/#${deflateRawSync(JSON.stringify(saved)).toString("base64url")}`;

for (const [name, engine] of Object.entries(engines))
  test(name, { timeout: 90_000 }, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    const { page, errors } = await open(browser, `${base}/`, { viewport: { width: 1280, height: 900 } });
    const headline = page.locator(".answer__headline");
    const says = (text) => headline.filter({ hasText: text }).waitFor({ timeout: 10_000 });
    const inside = page.frameLocator("#preview");

    await t.test("every example is explained, and the browser agrees", async () => {
      assert.equal(examples.length, expected.length);
      for (const [i, [text, value]] of expected.entries()) {
        await page.selectOption("#example", String(i));
        await says(text);
        await page.locator(".browser", { hasText: value }).waitFor();
      }
    });
    await t.test("mistakes in recipes and markup are listed, with their line", async () => {
      await page.selectOption("#example", "3");
      await page.locator(".finding", { hasText: "UB4001" }).waitFor();
      const near = page.locator(".finding", { hasText: "UB4002" });
      await near.getByRole("button", { name: "HTML, line 6" }).click();
      const selected = await page.locator("#html").evaluate((e) => e.value.slice(e.selectionStart, e.selectionEnd));
      assert.match(selected, /dnager/);
      for (const editor of ["styles", "html"]) {
        const [lines, text] = await Promise.all([`#${editor}-lines`, `#${editor}`].map((e) => page.locator(e).boundingBox()));
        assert.ok(Math.abs(lines.height - text.height) < 2, `line numbers beside all of the ${editor}`);
      }
    });
    await t.test("clicking an element asks about it", async () => {
      await page.selectOption("#example", "1");
      await says("color: black");
      await inside.getByText("Copy").click();
      await page.locator(".candidate").first().waitFor();
      assert.equal(await page.inputValue("#select"), "body > div:nth-child(1) > button:nth-child(1)");
      await says("color: black");
      await page.getByLabel("hovered").check();
      await says("color: royalblue");
    });
    await t.test("typing changes the preview and the answer", async () => {
      await page.selectOption("#example", "0");
      await says("padding: 12px 24px");
      await page.fill("#styles", ".compact { padding: 7px !important }\n.btn { padding: 1px }\n@media (width < 300px) { .btn { padding: 2px !important } }");
      await says("padding: 7px");
      await page.locator(".browser", { hasText: "7px" }).waitFor();
      await page.locator("#width").fill("250");
      await says("padding: 2px");
      await page.locator(".browser", { hasText: "2px" }).waitFor();
      await page.fill("#html", "<main><p>x</main>");
      await says("in the HTML");
      await page.fill("#styles", "@recipe a { color red; }");
      await says("Fix the errors first.");
    });
    await t.test("a copied link brings everything back", async () => {
      await page.selectOption("#example", "1");
      await says("color: black");
      await page.getByLabel("pressed").check();
      await says("color: royalblue");
      await page.fill("#styles", `${await page.inputValue("#styles")}/* ä€😀 */`);
      await page.click("#share");
      await page.waitForFunction(() => location.hash.length > 1);
      const other = await open(browser, page.url());
      await other.page.locator(".answer__headline", { hasText: "color: royalblue" }).waitFor();
      assert.match(await other.page.inputValue("#styles"), /ä€😀/);
      assert.deepEqual(other.errors, []);
      await other.page.close();
    });
    // WebKit says this about the scripts with which these tests look into the preview.
    assert.deepEqual(errors.filter((e) => !e.startsWith("Blocked script execution in 'about:srcdoc'")), []);

    await t.test("a link cannot run code, load anything or leave the page", async () => {
      const other = await browser.newPage();
      const asked = [];
      const stranger = createServer((q, s) => (asked.push(q.url), s.end()));
      await new Promise((ok) => stranger.listen(0, "127.0.0.1", ok));
      t.after(() => stranger.close());
      const bad = `http://127.0.0.1:${stranger.address().port}/x`;
      assert.equal((await fetch(`${bad}?counts`)).status, 200);
      const html = `<main><script>parent.document.title = "bad"</script><p id="p" onclick="parent.document.title='bad'"><img src="${bad}" onerror="parent.document.title='bad'"></p>
<a href="${bad}">away</a><form action="${bad}"><button>send</button></form><svg onload="parent.document.title='bad'"></svg>
<iframe src="${bad}"></iframe><meta http-equiv="refresh" content="0;url=${bad}"></main>`;
      const styles = `@import "${bad}"; p { background: url(${bad}); top: 0 } </style><script>parent.document.title = "bad"</script>`;
      await other.goto(link({ styles, html, select: '<img src=x onerror="document.title=1">', property: "<b>top</b>", states: 7, width: "x" }));
      await other.locator(".answer__headline").waitFor();
      const frame = other.frameLocator("#preview");
      await frame.getByText("away").click();
      await frame.getByText("send").click();
      await other.waitForTimeout(500);
      assert.match(await other.title(), /^Ubis playground/);
      assert.deepEqual(asked, ["/x?counts"], "nothing but the check that it counts");
      assert.equal(await frame.getByText("away").count(), 1, "the preview is still there");
      assert.equal(await other.locator(".answer img, .answer b").count(), 0);
      await other.close();
    });
    await t.test("a damaged link, or one that unpacks to too much, opens an example", async () => {
      const bomb = deflateRawSync(Buffer.alloc(50_000_000, 97)).toString("base64url");
      for (const hash of ["%%%", "abcd", bomb]) {
        const other = await browser.newPage();
        await other.goto(`${base}/#${hash}`);
        await other.locator(".answer__headline").waitFor();
        await other.waitForFunction(() => document.getElementById("styles").value.includes(".compact"));
        await other.close();
      }
    });
  });
