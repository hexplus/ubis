// The published Tailwind (3 and 4) and Bootstrap: a class that `ubis check`
// calls useless (UB5001) can be taken away in browsers without a change, at
// any width, in the dark, and under the pointer.
import assert from "node:assert/strict";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { compile } from "@tailwindcss/node";
import postcss from "postcss";
import tailwind3 from "tailwindcss-3";
import { engines, random, root, seed, ubis } from "./support.mjs";

const r = random(seed + 91);
const modules = join(root, "tests/browser/node_modules");

const shared = [
  "p-4", "p-8", "px-2", "py-3", "pt-1", "ps-2", "m-2", "mx-auto", "mt-4", "-mt-2", "flex", "grid", "block", "inline-flex", "hidden", "flex-col", "flex-row", "items-center", "items-start",
  "justify-between", "gap-2", "gap-x-4", "gap-4", "text-sm", "text-lg", "text-red-500", "text-blue-700", "text-center", "text-left", "font-bold", "font-normal", "leading-tight", "leading-loose",
  "bg-white", "bg-red-500", "bg-red-500/50", "border", "border-2", "border-t-4", "border-red-500", "border-t-blue-500", "border-dashed", "rounded", "rounded-lg", "rounded-t-sm", "shadow", "shadow-lg", "ring-2", "opacity-50", "opacity-100",
  "w-full", "w-1/2", "h-4", "size-6", "max-w-md", "min-w-0", "absolute", "relative", "inset-0", "top-1", "inset-x-2", "z-10", "z-20", "overflow-hidden", "overflow-x-auto", "truncate", "underline", "no-underline", "italic", "not-italic", "uppercase",
  "transition", "transition-colors", "duration-200", "translate-x-1", "translate-y-2", "rotate-3", "scale-95", "blur", "brightness-50", "space-x-2", "space-x-4", "divide-y", "divide-x-2", "line-through",
  "p-[3px]", "[padding:5px]", "[--x:1px]", "[color:red]", "text-[13px]", "text-[red]", "w-[calc(100%-1rem)]",
];
const variants = ["", "", "", "", "", "", "sm:", "md:", "lg:", "max-md:", "hover:", "dark:", "md:hover:", "first:", "before:", "*:", "motion-safe:", "focus:"];
const important = { 3: (c, v) => `${v}!${c}`, 4: (c, v) => `${v}${c}!` };
/** Neighbours in a list are often about the same, so that they meet. */
const near = (list) => {
  const from = r.int(list.length);
  return () => list[(from + r.int(12)) % list.length];
};
const utility = (version, extra) => () => {
  const one = near([...shared, ...extra]);
  const some = [r.pick(variants), r.pick(variants)];
  return () => {
    const v = r.pick(some);
    const c = one();
    if (version === 3 && v === "*:") return c;
    return r.next() < 0.06 && !c.includes("[-") ? important[version](c, v) : v + c;
  };
};
const bootstrap = [
  "p-1", "p-5", "px-3", "py-2", "pt-4", "p-md-4", "m-2", "mx-auto", "mt-3", "mb-0", "m-lg-5", "d-none", "d-flex", "d-block", "d-md-none", "d-md-block", "d-lg-flex", "flex-column", "flex-md-row", "row", "col", "col-6", "col-md-4", "g-3", "gx-5", "container", "container-fluid",
  "btn", "btn-primary", "btn-outline-danger", "btn-sm", "btn-lg", "text-danger", "text-success", "text-muted", "text-center", "text-md-start", "fw-bold", "fw-normal", "fs-3", "lead", "small", "h1", "bg-primary", "bg-light", "text-bg-dark", "border", "border-0", "border-top", "border-danger", "rounded", "rounded-0", "rounded-pill", "shadow", "shadow-none",
  "alert", "alert-warning", "badge", "card", "card-body", "list-group-item", "nav-link", "active", "disabled", "form-control", "form-control-lg", "is-invalid", "w-100", "w-50", "h-100", "position-relative", "position-absolute", "top-0", "overflow-hidden", "align-items-center", "justify-content-between", "gap-2", "opacity-50", "table", "table-sm", "visually-hidden", "collapse", "fade", "show",
];

const input4 = `@import "tailwindcss"; @utility tab-4 { tab-size: 4; padding: 7px; } @theme { --color-brand: #123456; } .own { padding: 1px; color: tan }`;
const kits = {
  "Tailwind 4": {
    list: utility(4, ["own", "tab-4", "bg-brand", "text-brand", "@container", "@md:p-1", "inset-ring", "not-hover:p-2", "text-shadow-sm"]),
    build: async (names) => (await compile(input4, { base: modules, onDependency() {} })).build(names),
  },
  "Tailwind 3": {
    list: utility(3, ["own", "bg-opacity-50", "flex-shrink-0"]),
    build: async (names) => {
      const config = { content: [{ raw: names.join(" "), extension: "html" }], darkMode: "media" };
      const css = "@tailwind base; @tailwind components; @tailwind utilities; @layer components { .own { padding: 1px; color: tan } }";
      return (await postcss([tailwind3(config)]).process(css, { from: undefined })).css;
    },
  },
  "Bootstrap 5": { list: () => near(bootstrap), copy: "bootstrap/dist/css/bootstrap.css" },
  "Bootstrap 5, minified": { list: () => near(bootstrap), copy: "bootstrap/dist/css/bootstrap.min.css" },
};

/** What people write, and whether something is wrong with it. */
const known = {
  "Tailwind 4": [["p-4 p-8", "p-4"], ["p-8 p-4", "p-4"], ["hover:p-2 hover:p-3", "hover:p-2"], ["text-red-500 text-blue-700", /text-/], ["p-4! p-8", "p-8"], ["p-4 md:p-8"], ["p-4 hover:p-8"], ["px-2 p-4"], ["hidden md:flex"], ["bg-white dark:bg-black"], ["text-sm leading-tight"], ["p-4 [padding:5px]", /p/], ["border border-red-500"]],
  "Tailwind 3": [["p-4 p-8", "p-4"], ["hover:p-2 hover:p-3", "hover:p-2"], ["!p-4 p-8", "p-8"], ["p-4 md:p-8"], ["px-2 p-4"], ["hidden md:flex"], ["bg-white dark:bg-black"], ["shadow ring-2"], ["translate-x-1 rotate-3"]],
  "Bootstrap 5": [["p-1 p-5", "p-1"], ["text-danger text-success", /text-/], ["btn btn-primary"], ["btn btn-primary btn-lg"], ["d-none d-md-block"], ["col-6 col-md-4"], ["p-5 pt-4"], ["alert alert-warning"], ["row g-3 gx-5"], ["border border-danger"]],
};
known["Bootstrap 5, minified"] = known["Bootstrap 5"];

const dir = mkdtempSync(join(tmpdir(), "ubis-kits-"));
after(() => rmSync(dir, { recursive: true, force: true }));
const escape = (s) => s.replaceAll("&", "&amp;").replaceAll('"', "&quot;");

for (const [name, kit] of Object.entries(kits)) {
  const home = mkdtempSync(join(dir, "k"));
  const elements = [...known[name].map(([c]) => c.split(" ")), ...Array.from({ length: 220 }, () => [...new Set(r.some(2, 6, kit.list()))])];
  let claims;
  let html;
  let css;

  test(`${name}: what is found (seed ${seed})`, async () => {
    if (kit.copy) cpSync(join(modules, kit.copy), join(home, "kit.css"));
    else writeFileSync(join(home, "kit.css"), await kit.build([...new Set(elements.flat())]));
    html = ["<!doctype html>", ...elements.map((c) => `<div class="${escape(c.join(" "))}">x<i>y</i><i>z</i></div>`)].join("\n");
    writeFileSync(join(home, "p.html"), html);
    const out = JSON.parse(ubis(["check", "p.html", "kit.css", "--format", "json"], home));
    claims = out.diagnostics
      .filter((d) => d.code === "UB5001")
      .flatMap((d) => {
        const [, name] = /`(.+?)` does nothing/.exec(d.message);
        return d.locations.filter((l) => l.file === "p.html").map((l) => ({ at: l.line - 2, name, message: d.message, severity: d.severity }));
      });
    for (const [i, [list, useless]] of known[name].entries()) {
      const found = claims.filter((c) => c.at === i).map((c) => c.name);
      if (!useless) assert.deepEqual(found, [], list);
      else assert(found.length === 1 && (useless.test?.(found[0]) ?? found[0] === useless), `${list}: ${found}`);
    }
    assert(claims.length > 15, String(claims.length));
  });

  for (const [engine, type] of Object.entries(engines))
    test(`${name}: taking it away changes nothing (${engine})`, { timeout: 120_000 }, async (t) => {
      const browser = await type.launch();
      try {
        const page = await browser.newPage();
        // The class that wins in the first element.
        const control = { at: 0, name: elements[0][1] };
        css ??= readFileSync(join(home, "kit.css"), "utf8");
        for (const [width, colorScheme] of [[400, "light"], [700, "dark"], [800, "light"], [1300, "dark"]]) {
          await page.setViewportSize({ width, height: 600 });
          await page.emulateMedia({ colorScheme, reducedMotion: width === 700 ? "reduce" : "no-preference" });
          // `:hover` and `:focus` as a class, on which nothing else depends.
          for (const active of [false, true]) {
            const text = active ? css.replaceAll(/:(hover|focus)(?![\w-])/g, ":not(.never)").replaceAll("@media (hover: hover)", "@media all") : css;
            await page.setContent(html.replace("<!doctype html>", () => `<!doctype html><style>${text}\n*, ::before, ::after { transition: none !important; animation: none !important }</style>`));
            const changes = await page.evaluate((claims) => {
              const of = (e, part) => {
                const s = getComputedStyle(e, part);
                // WebKit gives custom properties in another order each time.
                return [...s].sort().map((n) => `${n}: ${s.getPropertyValue(n)}`).join("; ");
              };
              const names = [...new Set([...document.styleSheets[0].ownerNode.textContent.matchAll(/--[\w-]+(?=:)/g)].map((m) => m[0]))];
              const read = (e) => {
                const own = getComputedStyle(e);
                return [of(e), of(e, "::before"), of(e.children[0]), of(e.children[1]), ...names.map((n) => `${n}: ${own.getPropertyValue(n)}`)].join("; ");
              };
              const all = document.querySelectorAll("body > div");
              return claims.map(({ at, name }) => {
                const e = all[at];
                const had = read(e).split("; ");
                const before = e.className;
                e.classList.remove(name);
                const now = read(e).split("; ");
                e.className = before;
                return had.flatMap((x, i) => (x !== now[i] ? [`${x} -> ${now[i]}`] : [])).slice(0, 5).join("; ");
              });
            }, [...claims, control]);
            assert.notEqual(changes.pop(), "", "a class that does something is noticed");
            for (const [i, { at, message }] of claims.entries()) {
              assert.equal(changes[i], "", `${message} at ${width}px, ${colorScheme}, active: ${active}, in "${elements[at].join(" ")}"`);
            }
          }
        }
        t.diagnostic(`${claims.length} found`);
      } finally {
        await browser.close();
      }
    });
}
