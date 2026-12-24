// The same class strings in every framework, built for production. Each page
// has the same buttons, so one test covers all of them.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { engines, open, root, serve, sh, ubis } from "./support.mjs";

const at = (...p) => join(root, "examples", ...p);
const builds = [
  { dir: "vite-frameworks", out: "src/generated", build: "npx vite build" },
  { dir: "next", out: "generated", build: "npx next build" },
  { dir: "astro", out: "src/generated", build: "npx astro build" },
  { dir: "angular", out: "src/generated", build: "npx ng build" },
];
const env = { ...process.env, NEXT_TELEMETRY_DISABLED: "1", ASTRO_TELEMETRY_DISABLED: "1", NG_CLI_ANALYTICS: "false" };
await Promise.all(
  builds.map(({ dir, out, build }) => {
    ubis(["compile", "--strict", "--input", at("styles"), "--out-dir", at(dir, out)]);
    return sh(build, { cwd: at(dir), env });
  }),
);

const [vite, astro, angular] = await Promise.all([
  serve(at("vite-frameworks/dist")),
  serve(at("astro/dist")),
  serve(at("angular/dist/app/browser")),
]);
const next = spawn(process.execPath, [at("next/node_modules/next/dist/bin/next"), "start", "-p", "0", "-H", "127.0.0.1"], {
  cwd: at("next"),
  env,
});
const nextBase = await new Promise((ok, fail) => {
  let log = "";
  next.stdout.on("data", (d) => {
    log += d;
    const url = log.match(/http:\/\/127\.0\.0\.1:\d+/);
    if (url) ok(url[0]);
  });
  next.stderr.on("data", (d) => (log += d));
  next.on("exit", () => fail(new Error(log)));
});
test.after(() => {
  next.kill();
  for (const s of [vite, astro, angular]) s.close();
});

const pages = {
  Vue: `${vite.base}/vue.html`,
  Svelte: `${vite.base}/svelte.html`,
  SolidJS: `${vite.base}/solid.html`,
  SibuJS: `${vite.base}/sibujs.html`,
  Astro: `${astro.base}/`,
  Angular: `${angular.base}/`,
  "Next.js": `${nextBase}/`,
};
const primary = "rgb(36, 87, 214)";
const danger = "rgb(179, 38, 30)";
const surface = "rgb(232, 236, 245)";

for (const [name, engine] of Object.entries(engines))
  test(name, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());

    for (const [framework, url] of Object.entries(pages))
      await t.test(framework, async () => {
        const { page, errors, is } = await open(browser, url);
        await page.locator("#dynamic").waitFor();
        await page.waitForLoadState("networkidle");
        await is("#static", "backgroundColor", danger);
        await is("#static", "paddingLeft", "24px");
        await is("#dynamic", "backgroundColor", primary);
        await is("#dynamic", "paddingLeft", "16px");
        await page.click("#set-danger");
        await page.click("#toggle-size");
        await page.locator("#dynamic.danger.lg").waitFor();
        await is("#dynamic", "backgroundColor", danger);
        await is("#dynamic", "paddingLeft", "24px");
        await page.click("#toggle-size");
        await page.locator("#dynamic:not(.lg)").waitFor();
        await is("#dynamic", "paddingLeft", "16px");
        assert.deepEqual(errors, []);
      });

    await t.test("server markup is styled before, and without, any script", async () => {
      for (const url of [pages["Next.js"], pages.Astro]) {
        const { is } = await open(browser, url, { javaScriptEnabled: false });
        await is("#static", "backgroundColor", danger);
        await is("#from-server", "backgroundColor", danger);
        await is("#dynamic", "backgroundColor", primary);
      }
    });

    await t.test("Next.js hydrates and navigates on the client", async () => {
      const { page, errors, is } = await open(browser, pages["Next.js"]);
      await page.evaluate(() => (window.same = true));
      await page.click("#next-page");
      await page.locator("#other").waitFor();
      await is("#other", "backgroundColor", surface);
      assert.equal(await page.evaluate(() => window.same), true, "no full page load");
      assert.deepEqual(errors, []);
    });
  });

test("the checker accepts every example", () => {
  const sources = ["html/index.html", "react-vite/src", "vite-frameworks/src", "next/app", "astro/src", "angular/src"];
  ubis(["check", "--strict", "--input", at("styles"), "--markup", ...sources.map((s) => at(s))]);
  assert.ok(readFileSync(at("next/app/page.jsx"), "utf8").includes('className="button danger lg"'));
});
