// The reference applications, built for production, in every engine.
import assert from "node:assert/strict";
import { execSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { originalPositionFor, TraceMap } from "@jridgewell/trace-mapping";
import { engines, open, root, serve, ubis } from "./support.mjs";

const html = join(root, "examples/html");
const react = join(root, "examples/react-vite");
const styles = join(root, "examples/styles");
ubis(["compile", "--strict", "--input", styles, "--out-dir", join(html, "generated")]);
ubis(["compile", "--strict", "--input", styles, "--out-dir", join(react, "src/generated")]);
execSync("npm run typecheck && npx vite build", { cwd: react, stdio: "pipe" });

const { base, close } = await serve(join(root, "examples"));

const primary = "rgb(36, 87, 214)";
const primaryHover = "rgb(23, 67, 179)";
const danger = "rgb(179, 38, 30)";
const surface = "rgb(232, 236, 245)";
const surfaceDark = "rgb(42, 51, 71)";

test.after(close);

for (const [name, engine] of Object.entries(engines))
  test(name, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    const at = (path, options) => open(browser, base + path, options);

    await t.test("plain HTML", async () => {
      const { page, errors, is } = await at("/html/index.html");
      await is("#default", "backgroundColor", primary);
      await is("#explicit", "backgroundColor", primary);
      await is("#danger", "backgroundColor", danger);
      for (const id of ["#reordered", "#qualified"]) {
        await is(id, "backgroundColor", danger);
        await is(id, "paddingLeft", "24px");
      }
      await is("#explicit", "paddingLeft", "16px");
      // Modifiers do nothing without a recipe.
      await is("#stray", "backgroundColor", "rgba(0, 0, 0, 0)");
      await is("#stray", "paddingLeft", "0px");
      await is("#default", "paddingLeft", "16px");
      await is("#danger", "paddingLeft", "24px");
      await is("#disabled", "opacity", "0.6");
      // The composed recipe listed later owns inline padding only.
      await is("#checkout", "paddingLeft", "6px");
      await is("#checkout", "paddingTop", "16px");
      await is("#checkout", "fontWeight", "600");
      // A theme on part of the page.
      await is("#header", "backgroundColor", surfaceDark);
      await page.hover("#default");
      await is("#default", "backgroundColor", primaryHover);
      await page.hover("#danger");
      await is("#default", "backgroundColor", primary);
      await page.locator("#default").focus();
      await page.keyboard.press("Shift+Tab");
      await page.locator("#default").focus();
      await is("#default", "outlineStyle", "solid");
      await page.evaluate(() => document.querySelector("#default").classList.add("danger"));
      await is("#default", "backgroundColor", danger);
      assert.equal(await page.evaluate(() => document.scripts.length), 0);
      assert.deepEqual(errors, []);
    });

    await t.test("third-party CSS on the same page", async () => {
      const { page, is } = await at("/html/index.html");
      const css = "@layer base { .button { color: red } } .danger { background-color: rgb(1, 2, 3); top: 7px } .btn-lg { left: 9px }";
      await page.evaluate((css) => (document.head.prepend(document.createElement("style")), (document.querySelector("style").textContent = css)), css);
      await page.evaluate(() => document.querySelector("#danger").classList.add("btn-lg"));
      // Equal specificity: a recipe loaded later wins what it sets, and the rest still applies.
      await is("#danger", "backgroundColor", danger);
      await is("#danger", "top", "7px");
      await is("#danger", "left", "9px");
      await is("#qualified", "top", "auto");
      await is("#danger", "color", "rgb(255, 255, 255)");
    });

    await t.test("dark theme from the environment, unless chosen", async () => {
      const { page, is } = await at("/html/index.html", { colorScheme: "dark" });
      await page.evaluate(() => document.querySelector("#default").classList.add("secondary"));
      await is("#default", "backgroundColor", surfaceDark);
      await page.evaluate(() => (document.documentElement.dataset.ubisTheme = "light"));
      await is("#default", "backgroundColor", surface);
    });

    await t.test("React and Vite production build", async () => {
      const { page, errors, is } = await at("/react-vite/dist/index.html");
      for (const id of ["#plain", "#helper"]) {
        await is(id, "backgroundColor", primary);
        await is(id, "paddingLeft", "16px");
      }
      await is("#checkout", "paddingLeft", "6px");
      await page.click("#set-danger");
      await page.click("#toggle-size");
      for (const id of ["#plain", "#helper"]) {
        await is(id, "backgroundColor", danger);
        await is(id, "paddingLeft", "24px");
      }
      await page.click("#toggle-size");
      await is("#plain", "paddingLeft", "16px");
      assert.deepEqual(errors, []);
    });
  });

test("source map points at the recipe", () => {
  const out = readFileSync(join(html, "generated/ubis.css"), "utf8").split("\n");
  const map = new TraceMap(readFileSync(join(html, "generated/ubis.css.map"), "utf8"));
  const src = readFileSync(join(styles, "button.ubis.css"), "utf8").split("\n");
  const want = "background-color: var(--color-danger);";
  const line = out.findIndex((l) => l.includes(want));
  const column = out[line].indexOf("background");
  const at = originalPositionFor(map, { line: line + 1, column });
  assert.equal(at.source, "../../styles/button.ubis.css");
  assert.ok(src[at.line - 1].slice(at.column).startsWith(want));
});
