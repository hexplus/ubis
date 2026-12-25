// Whatever looks different after a change is an element that `ubis impact`
// names, or it says that something is not known.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { engines, random, seed, ubis } from "./support.mjs";

const PROJECTS = 250;
const r = random(seed + 22);
const classes = ["a", "b", "c", "d", "e", "f"];
const properties = ["--p", "--q", "--r"];
const colors = ["red", "blue", "tan", "navy", "teal"];

const compound = () => {
  const c = `.${r.pick(classes)}`;
  const n = r.next();
  if (n < 0.55) return c;
  if (n < 0.62) return `${c}.${r.pick(classes)}`;
  if (n < 0.68) return `${c}:not(.${r.pick(classes)})`;
  if (n < 0.74) return `:is(${c}, #${r.pick(["x", "y"])})`;
  if (n < 0.8) return `${c}:has(.${r.pick(classes)})`;
  if (n < 0.86) return `#${r.pick(["x", "y"])}`;
  if (n < 0.93) return r.pick(["p", "b", "section"]);
  if (n < 0.95) return r.pick(["*", "[title]", ":root"]);
  return `${c}::before`;
};
const selector = () => {
  const one = () => {
    const n = r.next();
    const second = compound();
    const first = compound().replace("::before", "");
    if (n < 0.65) return second;
    return `${first}${r.pick([" ", " > ", " + ", " ~ "])}${second}`;
  };
  return r.some(1, 2, one).join(", ");
};
const color = (deep = 0) =>
  r.next() < 0.45 && deep < 2 ? `var(${r.pick(properties)}${r.next() < 0.4 ? `, ${color(deep + 1)}` : ""})` : r.pick(colors);
const declaration = () => {
  const n = r.next();
  if (n < 0.3) return `${r.pick(properties)}: ${color()};`;
  if (n < 0.4) return `animation: ${r.pick(["spin", "turn"])} 9s paused;`;
  return `${r.pick(["color", "background-color", "outline-color", "border-top-color", "text-decoration-color"])}: ${color()};`;
};
const block = (head, deep = 0) => {
  const inside = r.some(1, 3, declaration);
  if (deep < 1 && r.next() < 0.2) inside.push(...block(r.pick(["&.b", ".c &", "& > .d", ".e", "& + &", "@media screen"]), 1));
  return [`${head} {`, ...inside, "}"];
};
const rule = () => {
  const n = r.next();
  if (n < 0.1) return [`@keyframes ${r.pick(["spin", "turn"])} {`, "from, to {", declaration(), "}", "}"];
  const lines = block(selector());
  if (n < 0.2) return [`@container style(${r.pick(properties)}: ${r.pick(colors)}) {`, ...lines, "}"];
  if (n < 0.25) return ["@layer x {", ...lines, "}"];
  if (n < 0.3) return [`@scope (.${r.pick(classes)}) {`, ...lines, "}"];
  return lines;
};
const element = (deep) => {
  const tag = r.pick(["section", "section", "b", "p"]);
  const id = r.next() < 0.1 ? ` id="${r.pick(["x", "y"])}"` : "";
  const list = r.some(0, 3, () => r.pick(classes)).join(" ");
  const style = r.next() < 0.1 ? ` style="${declaration()}"` : "";
  const title = r.next() < 0.05 ? ' title="t"' : "";
  const start = `<${tag}${id} class="${list}"${style}${title}>`;
  // A paragraph cannot have others inside of it.
  const inside = deep < 3 && tag === "section" ? r.some(0, 3, () => element(deep + 1)).flat() : [];
  return [start, ...inside, `</${tag}>`];
};

const root = mkdtempSync(join(tmpdir(), "ubis-impact-"));
const projects = Array.from({ length: PROJECTS }, (_, i) => {
  const css = r.some(3, 9, rule).flat();
  const script = r.next() < 0.4 ? `<script>for (const e of document.querySelectorAll("b")) e.classList.add("${r.pick(classes)}");</script>` : "";
  const html = ["<!doctype html>", "<html>", "<head>", '<link rel="stylesheet" href="a.css">', "</head>", "<body>"];
  html.push(...r.some(5, 9, () => element(0)).flat(), script, "</body>", "</html>");
  const dir = join(root, `${i}`);
  mkdirSync(dir);
  writeFileSync(join(dir, "a.css"), css.join("\n"));
  writeFileSync(join(dir, "p.html"), html.join("\n"));
  // Another value for one of the declarations.
  const lines = css.flatMap((l, k) => (/^[a-z-]+: .*;$/.test(l) ? [k] : []));
  const line = r.pick(lines);
  const now = [...css];
  now[line] = now[line].replace(/: .*;/, () => (now[line].startsWith("animation") ? ": none;" : ": rgb(1, 2, 3);"));
  const answer = JSON.parse(ubis(["impact", `a.css:${line + 1}`, "--format", "json"], dir));
  return { html: html.join("\n"), css: css.join("\n"), now: now.join("\n"), line: css[line], answer };
});
rmSync(root, { recursive: true });

/** Lines of the elements that look different, with those of what is around and before them. */
async function changed(page, { html, css, now }) {
  // The line of each element, for the comparison.
  const numbered = html
    .split("\n")
    .map((l, i) => l.replace(/^<(section|b|p|body|html)\b/, `$& data-line="${i + 1}"`))
    .join("\n")
    .replace(/<link[^>]*>/, "<style></style>");
  await page.setContent(numbered);
  return page.evaluate(
    ([css, now]) => {
      const watch = [
        "color", "background-color", "outline-color", "border-top-color", "text-decoration-color", "animation-name",
        "--p", "--q", "--r",
      ];
      const html = document.body.innerHTML;
      const elements = () => [...document.querySelectorAll("[data-line]")];
      const look = (text) => {
        document.querySelector("style").textContent = text;
        // New elements, as browsers can keep something of the old ones.
        document.body.innerHTML = html;
        return elements().map((e) =>
          [null, "::before"].map((q) => watch.map((p) => getComputedStyle(e, q).getPropertyValue(p)).slice(0, 6).join("|")).join("/"),
        );
      };
      const line = (e) => Number(e.dataset.line);
      const [a, b] = [look(css), look(now)];
      return elements().flatMap((e, i) => {
        if (a[i] === b[i]) return [];
        const around = [];
        const before = [];
        for (let x = e; x?.dataset?.line; x = x.parentElement) {
          if (x !== e) around.push(line(x));
          for (let y = x.previousElementSibling; y?.dataset?.line; y = y.previousElementSibling) before.push(line(y));
        }
        return [{ line: line(e), tag: e.localName, classes: [...e.classList], around, before }];
      });
    },
    [css, now],
  );
}

/** Does the answer name this element? */
function named(answer, e, html) {
  if (answer.unknown.some((u) => /can be any element|not followed|not understood/.test(u))) return true;
  const script = html.split("\n").findIndex((l) => l.startsWith("<script")) + 1;
  const near = (lines, place) => lines.includes(place.location.line) || place.location.line === script;
  if (answer.uses.some((u) => near([e.line, ...e.around], u.place))) return true;
  return answer.elements.some((x) =>
    x.places.some(
      (p) => (x.themselves && near([e.line], p)) || (x.inside && near(e.around, p)) || (x.after && near(e.before, p)),
    ),
  );
}

for (const [name, engine] of Object.entries(engines)) {
  test(`${name}: what looks different is named`, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    const page = await browser.newPage();
    let [seen, clear] = [0, 0];
    for (const p of projects) {
      const elements = await changed(page, p);
      seen += elements.length;
      clear += p.answer.unknown.length === 0;
      const missed = elements.filter((e) => !named(p.answer, e, p.html));
      assert.deepEqual(missed, [], `${p.line}\n${p.css}\n${p.html}\n${JSON.stringify(p.answer)}`);
    }
    assert.ok(seen > PROJECTS, `${seen} elements`);
    assert.ok(clear > PROJECTS / 3, `${clear} answers without anything unknown`);
    t.diagnostic(`${seen} elements in ${PROJECTS} projects; ${clear} answers have nothing unknown`);
  });
}
