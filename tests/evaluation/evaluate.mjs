// How many mistakes in CSS are found, and how much correct CSS is reported, by
// Ubis and by other tools. Three browsers decide what a mistake is: something
// that none of them accepts. See docs/evaluation.md.
//
// node evaluate.mjs [unseen | later | known]    which packages; writes tables
// SEED=n COUNT=n node evaluate.mjs      other mistakes, or more of each kind
// SHOW=Ubis node evaluate.mjs           what a tool gets wrong, to standard error
import { execFile } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import * as csstree from "csstree-validator";
import * as esbuild from "esbuild";
import { transform } from "lightningcss";
import * as playwright from "playwright";
import postcss from "postcss";
import stylelint from "stylelint";

const here = import.meta.dirname;
const exe = process.platform === "win32" ? "ubis.exe" : "ubis";
const ubis = join(here, "../../target/release", exe);
const work = mkdtempSync(join(tmpdir(), "ubis-evaluation-"));
process.on("exit", () => rmSync(work, { recursive: true, force: true }));

let state = Number(process.env.SEED ?? 1);
const count = Number(process.env.COUNT ?? 200);
const random = (n) => {
  state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff;
  return (state >> 8) % n;
};
const pick = (list) => list[random(list.length)];
const shuffled = (list) => {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const k = random(i + 1);
    [out[i], out[k]] = [out[k], out[i]];
  }
  return out;
};

// --- What is in the packages.

/** A share with one decimal, never rounded up: 100% means all. */
const part = (k, n) => `${Math.floor((1000 * k) / n) / 10}%`;

/** What was looked at to improve Ubis, first and later, and what was only measured. */
const GROUPS = {
  known: [
    "@blueprintjs/core", "@ionic/core", "@mantine/core", "@primer/css", "@radix-ui/themes", "@shoelace-style/shoelace",
    "ag-grid-community", "choices.js", "datatables.net-dt", "element-plus", "flatpickr", "fomantic-ui-css",
    "github-markdown-css", "gridstack", "nprogress", "photoswipe", "primeflex", "prismjs", "quill", "react-datepicker",
    "select2", "slick-carousel", "spectre.css", "vuetify",
  ],
  later: [
    "@angular/material", "@patternfly/patternfly", "@salesforce-ux/design-system", "@splidejs/splide", "@uswds/uswds",
    "@xterm/xterm", "dropzone", "govuk-frontend", "intl-tel-input", "jquery-ui", "maplibre-gl", "plyr", "sweetalert2",
    "tabulator-tables",
  ],
  unseen: [
    "@carbon/styles", "@coreui/coreui", "@fancyapps/ui", "@fortawesome/fontawesome-free", "@tabler/core", "chota",
    "cropperjs", "glightbox", "halfmoon", "handsontable", "nice-select2", "nouislider", "perfect-scrollbar", "tippy.js",
    "trix",
  ],
};
const PACKAGES = GROUPS[process.argv[2] ?? "unseen"];
const walk = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const path = join(dir, e.name);
    if (e.isDirectory()) return e.name === "node_modules" ? [] : walk(path);
    return e.name.endsWith(".css") ? [path] : [];
  });
const oneLine = (s) => s.replace(/\/\*[^]*?\*\//g, " ").replace(/\s+/g, " ").trim();
const styles = new Set();
/** Selectors, one for each shape: the names of classes make no difference. */
const lists = new Map();
const queries = new Set();
let files = 0;
const broken = [];
for (const name of PACKAGES)
  for (const file of walk(join(here, "node_modules", name))) {
    files++;
    let tree;
    try {
      tree = postcss.parse(readFileSync(file, "utf8"));
    } catch (e) {
      broken.push(`${file}: ${e.reason}, line ${e.line}`);
      continue;
    }
    tree.walkDecls((d) => {
      const inRule = d.parent.type === "rule";
      // What custom properties give is not known before a page exists.
      if (!inRule || d.prop.startsWith("--") || /\b(var|env|attr)\(/i.test(d.value)) return;
      const hack = d.raws.before.replace(/\/\*[^]*?\*\//g, "").trim();
      const end = d.important ? " !important" : "";
      styles.add(`${hack}${d.prop}: ${oneLine(d.value)}${end}`);
    });
    tree.walkRules((r) => {
      const frame = r.parent.type === "atrule" && /keyframes$/i.test(r.parent.name);
      if (frame || r.parent.type === "rule") return;
      const s = oneLine(r.selector);
      lists.set(s.replace(/([.#])-?[_a-z][\w-]*/gi, "$1"), s);
    });
    tree.walkAtRules(/^media$/i, (a) => void queries.add(oneLine(a.params)));
  }

/** One thing for each line, so that a line in a report says which one. */
const line = {
  style: (s) => `a { ${s}; }`,
  selector: (s) => `${s} { top: 0; }`,
  media: (s) => `@media ${s} { a { top: 0; } }`,
  rule: (s) => s,
};

// --- What browsers say.

const pages = [];
for (const engine of ["chromium", "firefox", "webkit"]) {
  const browser = await playwright[engine].launch();
  pages.push([browser, await browser.newPage()]);
}

/** For each thing, whether some browser accepts it. */
async function accepted(kind, things) {
  const ask = ([kind, things]) => {
    const style = document.createElement("style");
    document.head.append(style);
    const rules = (text) => ((style.textContent = text), [...style.sheet.cssRules]);
    // A feature that is not known is neither true nor false.
    const known = (f) => matchMedia(f).matches || matchMedia(`not ${f}`).matches;
    const media = (q) => {
      const text = rules(`@media ${q} { a { top: 0 } }`)[0]?.media.mediaText ?? "not all";
      const type = q.replace(/\((?:[^()]|\([^()]*\))*\)/g, "").match(/[a-z-]+/gi) ?? [];
      const words = ["all", "screen", "print", "only", "and", "or", "not"];
      const types = type.every((t) => words.includes(t.toLowerCase()));
      return text !== "not all" && types && (q.match(/\((?:[^()]|\([^()]*\))*\)/g) ?? []).every(known);
    };
    const how = {
      style: (s) => rules(`a { ${s}; }`)[0]?.style.length > 0,
      selector: (s) => rules(`${s} { top: 0 }`).length > 0,
      media: (q) => q.split(",").every((q) => /^\s*not all\s*$/.test(q) || media(q)),
      rule: (s) => rules(s).length > 0,
    }[kind];
    return things.map(how);
  };
  const answers = await Promise.all(pages.map(([, page]) => page.evaluate(ask, [kind, things])));
  return things.map((_, i) => answers.some((a) => a[i]));
}

// --- What the tools say.

const run = promisify(execFile);
/** What a program writes. Most end with 1 if they find something. */
const output = (program, args) =>
  run(program, args, { cwd: work, maxBuffer: 1 << 30 }).then(
    (o) => o.stdout,
    (e) => {
      if (e.code !== 1) throw e;
      return e.stdout;
    },
  );
/** For programs: `[file, line]` of each report about the files in a directory. */
const programs = {
  Ubis: async (dir) => {
    const found = JSON.parse(await output(ubis, ["check", "--notes", "--format", "json", dir])).diagnostics;
    return found.filter((d) => d.code < "UB1").flatMap((d) => d.locations.map((l) => [l.file, l.line]));
  },
  Biome: async (dir) => {
    const program = join(here, "node_modules/@biomejs/biome/bin/biome");
    const args = ["lint", "--reporter=github", "--max-diagnostics=none", "--files-max-size=100000000", dir];
    const found = (await output(process.execPath, [program, ...args])).matchAll(/title=(\S+?),file=(.*?),line=(\d+),/g);
    return [...found].filter((m) => /parse|Unknown|Invalid/.test(m[1])).map((m) => [m[2], +m[3]]);
  },
};
/** How often a tool stopped with an error of its own. */
let failed = 0;
/** For libraries: the lines that they report. */
const libraries = {
  Stylelint: async (code) => {
    // These say nothing about mistakes, and stop at some.
    const rules = { "no-descending-specificity": null, "no-duplicate-selectors": null };
    const config = { extends: "stylelint-config-recommended", rules };
    // One of its rules throws an error for a few selectors.
    const o = await stylelint.lint({ code, config, configBasedir: here }).catch(() => (failed++, null));
    if (!o) return [];
    const kind = /unknown|invalid|CssSyntaxError/;
    return o.results[0].warnings.filter((w) => kind.test(w.rule)).map((w) => w.line);
  },
  "csstree-validator": (code) => csstree.validate(code, "a.css").map((e) => e.line),
  "Lightning CSS": (code) => {
    const o = { filename: "a.css", code: Buffer.from(code), errorRecovery: true };
    return transform(o).warnings.map((w) => w.loc.line);
  },
  esbuild: async (code) => {
    const o = { loader: "css", logLevel: "silent", logLimit: 0 };
    return (await esbuild.transform(code, o)).warnings.map((w) => w.location.line);
  },
};

const spent = {};
let round = 0;
/** For each tool, whether it reports each thing. Mistakes get a file each, as
 * some tools stop at the first, or lose their way after it. */
async function ask(kind, things, apart) {
  const dir = `r${round++}`;
  mkdirSync(join(work, dir));
  const texts = things.map(line[kind]);
  const parts = apart ? texts : [texts.join("\n") + "\n"];
  for (const [i, text] of parts.entries()) writeFileSync(join(work, dir, `f${i}.css`), text);
  const out = {};
  const one = async ([tool, f]) => {
    const found = new Set((await f(apart ? dir : `${dir}/f0.css`)).map(([file, l]) => (apart ? +/f(\d+)\.css$/.exec(file)[1] : l - 1)));
    out[tool] = things.map((_, i) => found.has(i));
  };
  await Promise.all(Object.entries(programs).map(one));
  for (const [tool, f] of Object.entries(libraries)) {
    const start = performance.now();
    // Lightning CSS takes minutes for all at once.
    const size = apart ? 1 : 500;
    const found = new Set();
    for (let i = 0; i < texts.length; i += size)
      for (const l of await f(texts.slice(i, i + size).join("\n") + "\n")) found.add(apart ? i : i + l - 1);
    spent[tool] = (spent[tool] ?? 0) + performance.now() - start;
    out[tool] = things.map((_, i) => found.has(i));
  }
  return out;
}

const tools = ["Ubis", "Stylelint", "Biome", "csstree-validator", "Lightning CSS", "esbuild"];
const row = (cells) => console.log(`| ${cells.join(" | ")} |`);
const header = (cells) => (row(cells), row(cells.map(() => "---")));
const n = (list) => list.filter(Boolean).length;
const show = process.env.SHOW;
if (show) broken.forEach((b) => console.error("not read", b));

// --- Published CSS.

/** Written for one browser on purpose, or for an old one. */
const special = (s) => /^[^a-z]|^-|[:\s,(]-(webkit|moz|ms|o)-|progid|expression\(|\\\d|:-(webkit|moz|ms|o)|::?-/i.test(s);

console.log(`${files} files of ${PACKAGES.length} packages, seed ${process.env.SEED ?? 1}, ${broken.length} not read\n`);
header(["Published CSS", "Different", "Accepted by a browser", "By none", ...tools]);
const good = {};
for (const [name, kind, all] of [
  ["Declarations", "style", [...styles]],
  ["Selectors", "selector", [...lists.values()].filter((s) => !s.includes("&"))],
  ["Media queries", "media", [...queries]],
]) {
  const yes = await accepted(kind, all);
  good[kind] = all.filter((s, i) => yes[i] && !special(s));
  const said = await ask(kind, all);
  const wrong = (t) => n(all.map((_, i) => yes[i] && said[t][i]));
  row([`${name}, reported although accepted`, all.length, n(yes), all.length - n(yes), ...tools.map(wrong)]);
  const bad = all.map((s, i) => !yes[i] && !special(s));
  const found = (t) => n(all.map((_, i) => bad[i] && said[t][i]));
  row([`${name}, mistakes found`, "", "", n(bad), ...tools.map(found)]);
  if (show)
    for (const [i, s] of all.entries())
      if (yes[i] ? tools.some((t) => (show === "all" || t === show) && said[t][i]) : bad[i])
        console.error(yes[i] ? "accepted" : "mistake ", s, "|", tools.filter((t) => said[t][i]).join());
}

// --- Mistakes that are made here.

/** A word with one letter left out, doubled, replaced or exchanged. */
const typo = (word) => {
  const i = 1 + random(Math.max(1, word.length - 2));
  const other = "abcdefghijklmnopqrstuvwxyz"[random(26)];
  const [a, b, c] = [word.slice(0, i), word[i], word.slice(i + 1)];
  return pick([a + c, a + b + b + c, a + other + c, a + (c[0] ?? "") + b + c.slice(1)]);
};
/** Changes one of the places where `re` matches. */
const change = (s, re, f) => {
  const all = [...s.matchAll(re)];
  if (!all.length) return null;
  const m = pick(all);
  return s.slice(0, m.index) + f(m[0], m) + s.slice(m.index + m[0].length);
};
const value = (f) => (s) => {
  const at = s.indexOf(":") + 1;
  const v = f(s.slice(at));
  return v === null ? null : s.slice(0, at) + v;
};
// Words of the language, and not names, strings, addresses or colors.
const words = /(?<![\w#.@"'/\\-])[a-z][a-z-]{2,}(?![\w("'./\\-])/g;
const named = /^(animation|font|grid|counter|will|transition|content|container|view|quotes|list|page|cursor|src|scroll|position|anchor)/;
const mistakes = [
  ["Misspelled property", "style", (s) => s.replace(/^[a-z-]+/, typo)],
  ["Misspelled word in a value", "style", (s) => (named.test(s) ? null : value((v) => change(v, words, typo))(s))],
  ["Misspelled unit", "style", value((v) => change(v, /(?<=\d)[a-z]{2,4}\b/g, typo))],
  ["Unit left out", "style", value((v) => change(v, /(?<![\w#.])[1-9]\d*(px|r?em|m?s|deg)\b/g, (m) => /\d+/.exec(m)[0]))],
  ["Misspelled function", "style", value((v) => change(v, /[a-z][a-z-]+(?=\()/g, typo))],
  ["Color with a missing digit", "style", value((v) => change(v, /#[0-9a-f]{6}\b/gi, (m) => m.slice(0, -1)))],
  ["Value of another property", "style", (s) => s.slice(0, s.indexOf(":") + 1) + pick(good.style).replace(/^[^:]*:/, "")],
  ["One value too many", "style", value((v) => change(v, /\S+/g, (m) => `${m} ${m}`))],
  ["Semicolon left out", "style", (s) => `${s.replace(/ ?!important/, "")} ${pick(good.style)}`],
  ["Colon left out", "style", (s) => s.replace(":", "")],
  ["Misspelled pseudo-class or element", "selector", (s) => change(s, /(?<=[^\\]:)[a-z][a-z-]+/g, typo)],
  ["Misspelled media feature or word", "media", (s) => change(s, /[a-z][a-z-]+/g, typo)],
  ["Unit left out in a media query", "media", (s) => change(s, /[1-9]\d*(\.\d+)?(px|r?em)/g, (m) => /[\d.]+/.exec(m)[0])],
  [
    "Misspelled at-rule",
    "rule",
    () => `@${typo(pick(["media", "supports", "keyframes", "font-face", "container", "layer", "property"]))} x { a { top: 0; } }`,
  ],
];

console.log();
header(["Mistakes made here", "Tried", ...tools, "Ubis corrects it"]);
const sums = Object.fromEntries(tools.map((t) => [t, 0]));
let tried = 0;
for (const [name, kind, make] of mistakes) {
  const cases = new Map();
  const from = good[kind] ?? good.style;
  for (const s of shuffled(kind === "rule" ? Array(count).fill("") : [...from, ...from, ...from])) {
    if (cases.size >= count) break;
    const wrong = make(s);
    if (wrong !== null && wrong !== s) cases.set(wrong, s);
  }
  // Some are right by accident.
  const all = [...cases.keys()];
  const yes = await accepted(kind, all);
  const wrong = all.filter((s, i) => !yes[i]);
  const said = await ask(kind, wrong, true);
  const share = (k) => part(k, wrong.length);
  let corrected = "";
  if (/^Mis/.test(name) && kind !== "rule") {
    const file = join(work, "b.css");
    writeFileSync(file, wrong.map(line[kind]).join("\n") + "\n");
    await output(ubis, ["fix", "--suggested", "--allow-dirty", "b.css"]);
    const now = readFileSync(file, "utf8").split("\n");
    corrected = share(n(wrong.map((s, i) => now[i] === line[kind](cases.get(s)))));
  }
  tried += wrong.length;
  for (const t of tools) sums[t] += n(said[t]);
  row([name, wrong.length, ...tools.map((t) => share(n(said[t]))), corrected]);
  if (show && show !== "all")
    for (const [i, s] of wrong.entries()) if (!said[show][i]) console.error("missed", name, "|", s);
}
row(["All", tried, ...tools.map((t) => part(sums[t], tried)), ""]);
if (failed) console.log(`\nStylelint stopped with an error ${failed} time(s).`);
for (const [browser] of pages) await browser.close();
if (show) console.error(spent);
