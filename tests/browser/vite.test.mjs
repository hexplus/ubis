// The Vite plugin in a real dev server: styles change under a running page
// that keeps its state, and mistakes are shown without losing the last output.
import assert from "node:assert/strict";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { engines, open, root, serve } from "./support.mjs";

process.env.UBIS_BIN = join(root, "target/release/ubis");
// Not in test-results: Vite does not watch directories of that name.
const work = realpathSync.native(mkdtempSync(join(tmpdir(), "ubis-vite-")));

const until = async (what, f) => {
  for (const end = Date.now() + 8_000; Date.now() < end; await sleep(20)) if (await f()) return;
  assert.fail(`timed out: ${what}`);
};

/** A copy of an example that tests may edit, with its own styles. */
async function app(example, name) {
  const from = join(root, "examples", example);
  const dir = join(work, name);
  cpSync(from, dir, { recursive: true, filter: (p) => !/[\\/](node_modules|dist|generated)$/.test(p) });
  cpSync(join(root, "examples/styles"), join(dir, "styles"), { recursive: true });
  symlinkSync(join(from, "node_modules"), join(dir, "node_modules"), "junction");
  const settings = { input: ["styles"], outDir: "src/generated", markup: ["src"], externalCss: [], strict: true };
  const configure = (more) => writeFileSync(join(dir, "ubis.config.json"), JSON.stringify({ ...settings, ...more }));
  configure({});
  const vite = await import(pathToFileURL(join(from, "node_modules/vite/dist/node/index.js")));
  const lines = [];
  const customLogger = vite.createLogger("info");
  for (const k of ["info", "warn", "error"]) customLogger[k] = (m) => lines.push(`${k} ${m}`);
  const config = { root: dir, customLogger, cacheDir: join(dir, ".vite"), server: { host: "127.0.0.1", port: 0, fs: { strict: false } } };
  const recipe = join(dir, "styles/button.ubis.css");
  return { dir, configure, lines, config, vite, recipe, source: readFileSync(recipe, "utf8") };
}

const start = async (a) => {
  const server = await a.vite.createServer(a.config);
  await server.listen();
  return { server, base: `http://127.0.0.1:${server.httpServer.address().port}` };
};
const danger = "rgb(179, 38, 30)";
const color = (page, id) => page.locator(id).evaluate((e) => getComputedStyle(e).backgroundColor);

const react = await app("react-vite", "react");
const others = await app("vite-frameworks", "others");
const [r, o] = await Promise.all([start(react), start(others)]);
test.after(async () => {
  await Promise.all([r.server.close(), o.server.close()]);
  // Links first, so that nothing behind them is touched.
  for (const d of ["react", "others", "build", "watch", "routes"]) rmSync(join(work, d, "node_modules"), { force: true });
  rmSync(work, { recursive: true, force: true });
});

const pages = [
  { name: "React", a: react, url: `${r.base}/`, id: "#plain" },
  ...["vue", "svelte", "solid", "sibujs"].map((n) => ({ name: n, a: others, url: `${o.base}/${n}.html`, id: "#dynamic" })),
];

// One after another: they edit the same files.
for (const [name, engine] of Object.entries(engines))
  test(name, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());

    for (const { name, a, url, id } of pages)
      await t.test(`${name}: a style change keeps the page's state`, async () => {
        const { page, errors } = await open(browser, url);
        await page.locator(id).waitFor();
        await page.waitForLoadState("networkidle");
        await page.click("#set-danger");
        await until("danger", async () => (await color(page, id)) === danger);
        await page.evaluate(() => (window.same = true));
        writeFileSync(a.recipe, a.source.replace("#b3261e", "#010203"));
        await until("the new color", async () => (await color(page, id)) === "rgb(1, 2, 3)");
        writeFileSync(a.recipe, a.source);
        await until("the old color", async () => (await color(page, id)) === danger);
        assert.equal(await page.evaluate(() => window.same), true, "no reload");
        assert.deepEqual(errors, []);
        await page.close();
      });

    await t.test("a mistake is shown over the last good styles", async () => {
      const { page } = await open(browser, `${r.base}/`);
      await page.locator("#plain").waitFor();
      await page.waitForLoadState("networkidle");
      writeFileSync(react.recipe, react.source.replace("@variant tone(danger)", "@variant tone(dnager)"));
      const overlay = page.locator("vite-error-overlay");
      await overlay.waitFor({ state: "attached" });
      const said = await overlay.evaluate((e) => e.shadowRoot.textContent);
      assert.match(said, /UB1102/);
      assert.match(said, /did you mean `danger`/);
      assert.match(said, /button\.ubis\.css:\d+:\d+/);
      assert.equal(await color(page, "#plain"), "rgb(36, 87, 214)");
      writeFileSync(react.recipe, react.source);
      await overlay.waitFor({ state: "detached" });
      assert.equal(await color(page, "#plain"), "rgb(36, 87, 214)");
      await page.close();
    });
  });

test("a page that is opened later shows the mistakes there are, and no others", async (t) => {
  const browser = await engines.chromium.launch();
  t.after(() => browser.close());
  await until("no page", () => !r.server.ws.clients.size);
  const css = () => readFileSync(join(react.dir, "src/generated/ubis.css"), "utf8");
  const said = () => react.lines.filter((l) => /^error .*UB1102/s.test(l)).length;
  const before = said();
  writeFileSync(react.recipe, react.source.replace("@variant tone(danger)", "@variant tone(dnager)"));
  await until("the mistake", () => said() > before);
  // Not only the first one.
  for (const _ of [1, 2]) {
    const { page } = await open(browser, `${r.base}/`);
    await page.locator("vite-error-overlay").waitFor({ state: "attached", timeout: 5_000 });
    await page.close();
  }
  await until("no page", () => !r.server.ws.clients.size);
  // Again, so that this mistake is reported while nothing is open.
  const again = said();
  writeFileSync(react.recipe, react.source.replace("@variant tone(danger)", "@variant tone(dangre)"));
  await until("another mistake", () => said() > again);
  writeFileSync(react.recipe, react.source.replace("#b3261e", "#040506"));
  await until("its correction", () => css().includes("#040506"));
  await sleep(300);
  const { page } = await open(browser, `${r.base}/`);
  await page.waitForLoadState("networkidle");
  await sleep(300);
  assert.equal(await page.locator("vite-error-overlay").count(), 0, "it was corrected before the page was opened");
  await page.close();
  writeFileSync(react.recipe, react.source);
  await until("the original", () => css().includes("#b3261e"));
});

test("files that appear, settings, and markup are noticed", async () => {
  const css = () => readFileSync(join(react.dir, "src/generated/ubis.css"), "utf8");
  const extra = join(react.dir, "styles/extra.ubis.css");
  writeFileSync(extra, "@recipe extra { top: 0 }");
  await until("a new file", () => css().includes(".extra"));
  rmSync(extra);
  await until("a deleted file", () => !css().includes(".extra"));
  // Imported from outside of the directories that are listed.
  mkdirSync(join(react.dir, "shared"), { recursive: true });
  const shared = join(react.dir, "shared/base.ubis.css");
  writeFileSync(shared, "@recipe base { top: 1px }");
  writeFileSync(extra, '@import "../shared/base.ubis.css";');
  await until("an imported file", () => css().includes("top: 1px"));
  writeFileSync(shared, "@recipe base { top: 2px }");
  await until("a change in the imported file", () => css().includes("top: 2px"));
  rmSync(extra);
  await until("the import gone", () => !css().includes(".base"));
  // With `prune`, a class in the markup brings its variant.
  const lone = join(react.dir, "styles/lone.ubis.css");
  writeFileSync(lone, "@recipe lone { @axis z(zero, zebra) default(zero); left: 0; @variant z(zebra) { left: 73px } }");
  react.configure({ prune: true });
  await until("an unused recipe left out", () => !css().includes(".lone"));
  const used = join(react.dir, "src/used.html");
  writeFileSync(used, "<b class='lone'>");
  await until("the recipe", () => css().includes(".lone") && !css().includes("73px"));
  writeFileSync(used, "<b class='lone zebra'>");
  await until("its variant", () => css().includes("73px"));
  rmSync(used);
  rmSync(lone);
  react.configure({ namespace: "acme" });
  await until("a setting", () => css().includes(".acme-button"));
  react.configure({ namespace: "Not Valid" });
  await until("a bad setting", () => react.lines.some((l) => /^error .*kebab-case/.test(l)));
  react.configure({});
  await until("the setting back", () => css().includes("\n.button"));
  const page = join(react.dir, "src/page.html");
  writeFileSync(page, "<b class='button primary danger'>");
  await until("a markup error", () => react.lines.some((l) => /^error .*UB4001/s.test(l)));
  rmSync(page);
});

test("quick successive saves end with the last one", async () => {
  // As when a formatter rewrites a file right after it was saved.
  const page = await engines.chromium.launch().then((b) => (test.after(() => b.close()), b.newPage()));
  await page.goto(`${r.base}/`);
  await page.locator("#set-danger").click();
  let n = 0;
  for (const gap of [0, 5, 20, 40, 48, 55, 70, 90, 120]) {
    const write = () => writeFileSync(react.recipe, react.source.replace("#b3261e", `rgb(9, 9, ${++n})`));
    write();
    await sleep(gap);
    write();
    await sleep(gap);
    write();
    await until(`version ${n}, saved ${gap} ms apart`, async () => (await color(page, "#plain")) === `rgb(9, 9, ${n})`);
  }
  writeFileSync(react.recipe, react.source);
  await until("the original", async () => (await color(page, "#plain")) === danger);
});

test("a quiet server stays quiet", async () => {
  await sleep(300);
  const before = react.lines.length;
  await sleep(700);
  assert.equal(react.lines.length, before, "its own output must not trigger it");
});

test("a watching build follows recipes, new files, settings and mistakes", async () => {
  const a = await app("react-vite", "watch");
  const built = () => {
    try {
      const dir = join(a.dir, "dist/assets");
      return readdirSync(dir).filter((f) => f.endsWith(".css")).map((f) => readFileSync(join(dir, f), "utf8")).join("");
    } catch {
      return ""; // between two builds
    }
  };
  const watcher = await a.vite.build({ ...a.config, build: { watch: {}, minify: false } });
  let builds = 0;
  const errors = [];
  watcher.on("event", (e) => {
    if (e.code === "BUNDLE_START") builds++;
    if (e.code === "ERROR") errors.push(e.error.message);
    e.result?.close();
  });
  try {
    await until("the first build", () => built().includes("#b3261e"));
    writeFileSync(a.recipe, a.source.replace("#b3261e", "#010203"));
    await until("a change", () => built().includes("#010203"));
    writeFileSync(a.recipe, a.source.replace("@variant tone(danger)", "@variant tone(dnager)"));
    await until("a mistake", () => errors.some((m) => m.includes("UB1102")));
    writeFileSync(a.recipe, a.source);
    await until("its correction", () => built().includes("#b3261e"));
    const extra = join(a.dir, "styles/extra.ubis.css");
    writeFileSync(extra, "@recipe extra { top: 0 }");
    await until("a new file", () => built().includes(".extra"));
    writeFileSync(extra, "@recipe extra { top: 7px }");
    await until("a change in the new file", () => built().includes("7px"));
    a.configure({ namespace: "acme" });
    await until("a setting", () => built().includes(".acme-button"));
    await sleep(500);
    const before = builds;
    await sleep(700);
    assert.equal(builds, before, "its own output must not keep it going");
  } finally {
    await watcher.close();
  }
});

test("lazy routes bring their own recipes, in any order", async (t) => {
  const a = await app("react-vite", "routes");
  a.configure({ layer: "ui", split: true, markup: [] });
  writeFileSync(join(a.dir, "styles/own.ubis.css"), "@recipe left { color: rgb(1, 0, 0); order: 1 } @recipe right { color: rgb(2, 0, 0); order: 2 }");
  const page = (name) => `import "./generated/recipes/${name}.js"; document.body.insertAdjacentHTML("beforeend", '<b class="${name}">x</b>');`;
  for (const n of ["left", "right", "checkout-button"]) writeFileSync(join(a.dir, `src/${n}.js`), page(n));
  writeFileSync(join(a.dir, "src/main.tsx"), `
    import "./generated/ubis.css";
    const routes = { left: () => import("./left.js"), right: () => import("./right.js"), checkout: () => import("./checkout-button.js") };
    window.go = async (names) => { for (const n of names) await routes[n](); };
  `);
  await a.vite.build({ ...a.config, logLevel: "silent" });
  const sheets = readdirSync(join(a.dir, "dist/assets")).filter((f) => f.endsWith(".css"));
  assert.equal(sheets.length, 4, sheets.join());
  const site = await serve(join(a.dir, "dist"));
  t.after(site.close);
  const browser = await engines.chromium.launch();
  t.after(() => browser.close());
  const seen = [];
  for (const order of [["left", "right", "checkout"], ["checkout", "right", "left"]]) {
    const { page, errors } = await open(browser, `${site.base}/`);
    await page.evaluate((o) => window.go(o), order);
    const look = (s) => page.locator(s).evaluate((e) => [getComputedStyle(e).color, getComputedStyle(e).fontWeight].join());
    seen.push([await look(".left"), await look(".right"), await look(".checkout-button")]);
    assert.deepEqual(errors, []);
  }
  assert.deepEqual(seen[0], seen[1]);
  assert.match(seen[0][0], /rgb\(1, 0, 0\)/);
  assert.match(seen[0][2], /600$/);
});

test("builds fail for mistakes in recipes and markup, and say where", async () => {
  const a = await app("react-vite", "build");
  const build = () => a.vite.build({ ...a.config, logLevel: "silent" });
  await build();
  assert.ok(existsSync(join(a.dir, "dist/index.html")));
  writeFileSync(a.recipe, a.source.replace("@variant tone(danger)", "@variant tone(dnager)"));
  await assert.rejects(build, /UB1102[^]*button\.ubis\.css:\d+/);
  writeFileSync(a.recipe, a.source);
  for (const [classes, code] of [["button primary danger", /UB4001/], ["button dnager", /UB4002/]]) {
    writeFileSync(join(a.dir, "src/page.html"), `<b class='${classes}'>`);
    await assert.rejects(build, code);
  }
  rmSync(join(a.dir, "src/page.html"));
  await build();
  const bin = process.env.UBIS_BIN;
  process.env.UBIS_BIN = "ubis-is-not-here";
  await assert.rejects(build, /cannot run the ubis compiler \(ubis-is-not-here\): it was not found/);
  process.env.UBIS_BIN = bin;
});
