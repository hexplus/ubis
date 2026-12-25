// The same page with build tools other than Vite, minified, in every engine.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { test } from "node:test";
import { engines, open, root, serve, ubis } from "./support.mjs";

const app = join(root, "examples/bundlers");
const styles = join(root, "examples/styles");
ubis(["compile", "--strict", "--input", styles, "--out-dir", join(app, "src/generated")]);
execFileSync(process.execPath, ["build.mjs"], { cwd: app, stdio: "pipe" });

const { base, close } = await serve(join(app, "dist"));
test.after(close);

for (const [name, engine] of Object.entries(engines))
  test(name, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    for (const tool of ["webpack", "rspack", "esbuild", "postcss"])
      await t.test(tool, async () => {
        const { page, errors, is } = await open(browser, `${base}/${tool}/index.html`);
        for (const id of ["#plain", "#helper"]) {
          await is(id, "backgroundColor", "rgb(36, 87, 214)");
          await is(id, "paddingLeft", "16px");
        }
        await is("#checkout", "paddingLeft", "6px");
        await is("#checkout", "paddingTop", "8px");
        await page.hover("#plain");
        await is("#plain", "backgroundColor", "rgb(23, 67, 179)");
        await page.click("#set-danger");
        await page.click("#toggle-size");
        for (const id of ["#plain", "#helper"]) {
          await is(id, "backgroundColor", "rgb(179, 38, 30)");
          await is(id, "paddingLeft", "24px");
        }
        assert.deepEqual(errors, []);
      });
  });
