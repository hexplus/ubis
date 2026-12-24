// Split files must give what the single file gives, in whatever order they
// load, and pruned files what the full ones give. Random recipes, some of
// which reach into others, on random nested markup.
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { engines, random, root, seed, ubis } from "./support.mjs";

const r = random(seed + 7);
const props = ["order", "z-index", "scroll-margin-left", "scroll-margin", "orphans", "widows"];
const names = ["order", "z-index", "scroll-margin-left", "scroll-margin-top", "orphans", "widows"];
const decl = () => {
  const p = r.pick(props);
  return `${p}: ${1 + r.int(90)}${p.startsWith("scroll") ? "px" : ""}${r.next() < 0.05 ? " !important" : ""};`;
};
const block = () => r.some(1, 3, decl).join(" ");

const base = join(root, `tests/browser/test-results/split-${seed}`);
/** A set of recipes and a page that uses them. */
function project(g) {
  const dir = join(base, String(g));
  mkdirSync(dir, { recursive: true });
  const recipes = [];
  let source = "@tokens { --a: 1; }\n.plain { order: 7; orphans: 3 !important; }\n";
  for (let i = 0; i < 9; i++) {
    const name = `r${"abcdefghi"[i]}`;
    const values = [`on${i}x`, `of${i}x`].map((v) => v.replace(/\d/, (d) => "abcdefghi"[d]));
    const of = r.next() < 0.3 && recipes.length ? [r.pick(recipes)] : [];
    const other = recipes.length ? r.pick(recipes).name : "none";
    const reach = [`> .${other}`, `.${other}`, "> *", "i", ".x", `& > .${other}__part`, `:where(&) .${other}`];
    source += `@recipe ${name} {\n  @axis tone(${values.join(", ")}) default(${values[0]});\n`;
    if (of.length) source += `  @compose ${of[0].name}; @override order, z-index;\n`;
    source += `  ${block()}\n  @slot part { ${block()} }\n`;
    if (r.next() < 0.5) source += `  &.x { ${block()} }\n`;
    if (r.next() < 0.35) source += `  ${r.pick(reach)} { ${block()} }\n`;
    source += `  @variant tone(${values[0]}) { ${block()} }\n  @variant tone(${values[1]}) { ${block()} @slot part { ${block()} } }\n}\n`;
    recipes.push({ name, classes: [...(of[0]?.classes ?? []), name], values });
  }
  let id = 0;
  const element = (depth) => {
    const c = r.pick(recipes);
    const classes = [];
    if (r.next() < 0.8) classes.push(...c.classes, ...(r.next() < 0.4 ? [r.pick(c.values)] : []));
    if (r.next() < 0.3) classes.push(`${r.pick(recipes).name}__part`);
    if (r.next() < 0.3) classes.push("x");
    if (r.next() < 0.1) classes.push("plain");
    const inner = depth ? r.some(0, 3, () => element(depth - 1)).join("") : "";
    const tag = r.pick(["b", "i"]);
    return `<${tag} id="e${id++}" class="${classes.join(" ")}">\n${inner}</${tag}>\n`;
  };
  const html = r.some(12, 12, () => element(3)).join("");
  writeFileSync(join(dir, "a.ubis.css"), source);
  writeFileSync(join(dir, "page.html"), html);
  const config = (more) =>
    writeFileSync(join(dir, "ubis.config.json"), JSON.stringify({ input: ["a.ubis.css"], markup: ["page.html"], layer: "ui", ...more }));
  const css = (d) => readFileSync(join(dir, d, "ubis.css"), "utf8");
  config({});
  ubis(["compile", "--out-dir", "one"], dir);
  config({ prune: true });
  const pruned = JSON.parse(ubis(["compile", "--out-dir", "pruned", "--format", "json"], dir)).pruned;
  config({ split: true });
  ubis(["compile", "--out-dir", "many"], dir);
  let checked;
  try {
    checked = ubis(["check", "--format", "json"], dir);
  } catch (e) {
    checked = e.stdout; // it found errors
  }
  const lines = html.split("\n");
  const flagged = JSON.parse(checked)
    .diagnostics.filter((d) => ["UB4007", "UB4004"].includes(d.code))
    .map((d) => /id="(e\d+)"/.exec(lines[d.locations[0].line - 1])[1]);
  const parts = readdirSync(join(dir, "many/recipes")).filter((f) => f.endsWith(".css"));
  const many = [css("many"), ...parts.map((f) => readFileSync(join(dir, "many/recipes", f), "utf8"))];
  return { html, one: css("one"), pruned: css("pruned"), left: pruned.variants.length, many, flagged, elements: id };
}

rmSync(base, { recursive: true, force: true });
const projects = Array.from({ length: 24 }, (_, g) => {
  const p = project(g);
  const shuffled = () => [...p.many].sort(() => r.next() - 0.5);
  return { ...p, orders: [p.many, [...p.many].reverse(), shuffled(), shuffled()] };
});

test("the generator makes both separate files and reasons to share one", () => {
  const files = projects.map((p) => p.many.length - 1);
  assert.ok(files.some((n) => n >= 4) && files.some((n) => n <= 6), files.join());
  const flagged = projects.reduce((n, p) => n + p.flagged.length, 0);
  const elements = projects.reduce((n, p) => n + p.elements, 0);
  assert.ok(flagged > 0 && flagged < elements / 2, `${flagged} of ${elements}`);
  assert.ok(projects.some((p) => p.left > 0));
});

for (const [name, engine] of Object.entries(engines))
  test(`split and pruned files render the same in ${name} (seed ${seed})`, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    const page = await browser.newPage();
    const { wrong, excused, elements } = await page.evaluate(
      ({ projects, names }) => {
        const wrong = [];
        let [excused, elements] = [0, 0];
        for (const [g, p] of projects.entries()) {
          document.body.innerHTML = p.html;
          const all = [...document.body.querySelectorAll("*")];
          const render = (sheets) => {
            const styles = sheets.map((text) => Object.assign(document.createElement("style"), { textContent: text }));
            document.head.append(...styles);
            const out = all.map((e) => {
              const s = getComputedStyle(e);
              return names.map((n) => s.getPropertyValue(n));
            });
            styles.forEach((s) => s.remove());
            return out;
          };
          const want = render([p.one]);
          elements += all.length;
          const compare = (how, sheets, except) =>
            render(sheets).forEach((got, i) => {
              const differ = names.filter((_, k) => got[k] !== want[i][k]);
              if (!differ.length) return;
              // An element inherits these two from one that was reported.
              const inherited = differ.every((n) => n === "orphans" || n === "widows");
              const reported = (e) => e && (except.includes(e.id) || (inherited && reported(e.parentElement)));
              if (reported(all[i])) excused++;
              else wrong.push({ project: g, how, id: all[i].id, classes: all[i].className, want: want[i], got });
            });
          compare("pruned", [p.pruned], []);
          p.orders.forEach((o, k) => compare(`order ${k}`, o, p.flagged));
        }
        return { wrong, excused, elements };
      },
      { projects, names },
    );
    t.diagnostic(`${elements} elements; ${excused} differences that check reports`);
    assert.deepEqual(wrong.slice(0, 3), [], `${wrong.length} wrong`);
    assert.ok(excused > 0, "the reports are needed");
  });
