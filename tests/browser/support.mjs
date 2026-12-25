import assert from "node:assert/strict";
import { exec, execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { chromium, firefox, webkit } from "playwright";

export const root = fileURLToPath(new URL("../../", import.meta.url));
export const engines = { chromium, firefox, webkit };
const exe = process.platform === "win32" ? ".exe" : "";

/** Ask the kernel; see crates/cli/examples/oracle.rs. */
export function oracle(questions) {
  const out = execFileSync(`${root}target/release/examples/oracle${exe}`, {
    input: JSON.stringify(questions),
    maxBuffer: 1 << 28,
  });
  return JSON.parse(out);
}

export function ubis(args, cwd = root) {
  return execFileSync(`${root}target/release/ubis${exe}`, args, { cwd, encoding: "utf8", maxBuffer: 1 << 28 });
}

export const sh = promisify(exec);

const types = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".map": "application/json" };
/** Serve a directory; resolves to its address and a function that stops it. */
export async function serve(dir) {
  const server = createServer((q, s) => {
    const path = decodeURIComponent(new URL(q.url, "http://x").pathname);
    const file = resolve(join(dir, path.endsWith("/") ? `${path}index.html` : path));
    try {
      if (!file.startsWith(resolve(dir) + sep)) throw new Error("outside");
      const body = readFileSync(file);
      s.writeHead(200, { "content-type": types[extname(file)] ?? "application/octet-stream" }).end(body);
    } catch {
      s.writeHead(404).end();
    }
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  return { base: `http://127.0.0.1:${server.address().port}`, close: () => server.close() };
}

/** Open a page that collects everything a user would call an error. */
export async function open(browser, url, options) {
  const page = await browser.newPage(options);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && !m.location().url.includes("favicon") && errors.push(m.text()));
  page.on("response", (r) => r.status() >= 400 && !r.url().includes("favicon") && errors.push(r.url()));
  await page.goto(url);
  const is = async (selector, property, want) => {
    const got = await page.locator(selector).evaluate((e, p) => getComputedStyle(e)[p], property);
    assert.equal(got, want, `${selector} ${property}`);
  };
  return { page, errors, is };
}

/** Seeded, so a failure can be reproduced: SEED=n npm test. */
export const seed = Number(process.env.SEED ?? 20261223);
export function random(s = seed) {
  const next = () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const r = { next, int: (n) => Math.floor(next() * n), pick: (a) => a[Math.floor(next() * a.length)] };
  r.some = (min, max, f) => Array.from({ length: min + r.int(max - min + 1) }, f);
  return r;
}
