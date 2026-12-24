// What `explain` says about a completely described element must be so in browsers.
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { test } from "node:test";
import { engines, root, sh } from "./support.mjs";

/** A test in every engine that always closes its browser: an open one keeps the process alive. */
const each = (name, f) => {
  for (const [engine, type] of Object.entries(engines))
    test(`${name} (${engine})`, { timeout: 90_000 }, async () => {
      const browser = await type.launch();
      try {
        await f(await browser.newPage(), engine);
      } finally {
        await browser.close();
      }
    });
};

const first = Number(process.env.SEED ?? 5);
let seed = first;
const below = (n) => ((seed = (Math.imul(seed, 1103515245) + 12345) >>> 0), (seed >>> 8) % n);
const pick = (list) => list[below(list.length)];
const maybe = (n, f) => (below(n) === 0 ? f() : "");

// --- a page ----------------------------------------------------------------
const attrs = () => maybe(3, () => ` data-k="${pick(["x", "X", "xy"])}"`) + maybe(4, () => " disabled") + maybe(4, () => ' href="#"') + maybe(5, () => ' type="Text"');
const classes = () => ["a", "b", "c"].filter(() => below(2)).join(" ");
const node = (depth) => {
  const tag = depth ? pick(["div", "section", "fieldset", "x-y", "legend"]) : pick(["div", "button", "input", "a", "span"]);
  const own = classes();
  const open = `<${tag}${own && ` class="${own}"`}${attrs()}>`;
  if (tag === "input") return open;
  return `${open}${depth ? Array.from({ length: 1 + below(3) }, () => node(depth - 1)).join("") : "x"}</${tag}>`;
};

// --- styles ----------------------------------------------------------------
const compound = () =>
  pick([
    () => pick(["div", "button", "a", "*", "*|*", "*|div", "x-y"]),
    () => `.${pick("abc")}`,
    () => `.${pick("abc")}.${pick("abc")}`,
    () => pick(["[data-k]", "[data-k=x]", "[data-k=x i]", "[data-k^=x]", "[type=text]", "[class~=a]", "[class$=b]"]),
    () => pick([":disabled", ":enabled", ":any-link", ":checked", ":root", ":first-child", ":required"]),
    () => pick(["", ".a", "*"]) + pick([":hover", ":focus", ":focus-within", ":active", ":not(:hover)", ":focus-visible"]),
    () => `.a:not(${complex(1)})`,
    () => `:is(${complex(1)}, .${pick("abc")})`,
    () => `:where(${complex(1)})`,
    () => `${pick([".b", "", "div", ":not(.a)"])}:has(${pick([".a", "> .c", "+ .a", "~ .b", "~ * .c", "> .a + .b", ".a > :hover", ":focus", "> :first-child:last-child", complex(1)])})`,
    () => `:nth-child(${pick(["1", "n + 2", "even", "-n+2"])} of .${pick("abc")})`,
    () => `:${pick(["nth-child", "nth-last-child", "nth-of-type", "nth-last-of-type"])}(${pick(["1", "2", "odd", "2n", "n+2", "-n + 2", "3n - 1"])})`,
    () => `:${pick(["last-child", "only-child", "first-of-type", "last-of-type", "only-of-type", "empty"])}`,
  ])();
const complex = (depth = 0) => (below(2 + depth) ? compound() : `${compound()}${pick([" ", " > ", " > ", " + ", " ~ "])}${compound()}`);
const logical = ["scroll-margin-left", "scroll-margin-inline", "scroll-margin-inline-start", "scroll-margin-block", "scroll-margin-top", "scroll-margin", "_scroll-margin-left"];
const media = () =>
  pick(["print", "screen", "not print", "(width < 50em)", "(min-width: 800px)", "(600px < width <= 800px) and (orientation: landscape)", "(prefers-color-scheme: dark)", "(prefers-color-scheme)", "not (width > 1px)", "print, (height: 600px)", "(min-resolution: 1dpi)", "(prefers-reduced-motion)"]);
const container = () => pick(["(width > 500px)", "(min-width: 60em)", "page (inline-size = 800px)", "not (width > 500px)", "page (orientation: portrait)", "other (width > 1px)", "page", "(width < 1rem)", "(height: 600px) or style(--x: 1)"]);
const supports = () => pick(["(display: grid)", "(display:nope)", "not (display: nope)", "selector(a > b)", "(display: grid) and (not (selector(a > b)))", "(display: block)"]);
const root_ = () => pick([".a", ".b", ".c", "div", ".a > .b"]);
const limits = () => maybe(2, () => ` to (${pick([".a", "> .b", ".c .a", ":scope > div"])})`);
let value = 0;
const rule = () => {
  value++;
  const declaration = below(2) ? `order: ${value}` : `${pick(logical)}: ${value}px`;
  const body = `{ ${declaration}${maybe(8, () => " !important")} }`;
  const selector = complex() + maybe(12, () => `, ${pick([".a:nope", ".b::nope", "nope|a", ".c", "> .a", ".a || .b", ".1a", ""])}`) + maybe(15, () => "::before");
  return pick([
    ...Array(8).fill(`${selector} ${body}`),
    `@layer ${pick(["one", "two", "one.in"])} { ${selector} ${body} }`,
    `@layer { ${selector} ${body} }`,
    ...[1, 2, 3].map(() => `@media ${media()} { ${pick([`${selector} ${body}`, `@layer ${pick(["one", "three"])} { ${selector} ${body} }`])} }`),
    ...[1, 2, 3].map(() => `@scope (${root_()})${limits()} { ${pick([selector, ":scope", "& > .a", `.${pick("abc")}:hover`, ":scope > div .b"])} ${body} }`),
    `@scope (${root_()})${limits()} { @scope (${pick([root_(), root_(), ":scope", "> .a", ":scope > .b"])})${limits()} { ${pick([selector, ":scope", "& > .a", ":scope > * > .b"])} ${body} } }`,
    `.${pick("abc")} { @scope (${pick(["&", "> .b", ".a"])}) { ${pick([":scope", ".b", "*"])} ${body} } }`,
    `@container ${container()} { ${selector} ${body} }`,
    `@supports ${supports()} { ${selector} ${body} }`,
    `.${pick("abc")} { &${pick([".a", ".b", " .c", " > .a"])} ${body} }`,
    `@import "data:text/css,@layer two{}";`,
  ]);
};

/** The opening tags around an element, as command-line options. */
const describe = (line) =>
  line.flatMap(({ tag, classes, attrs, states }, i) =>
    i
      ? ["--parent", tag + classes.map((c) => `.${c}`).join("") + attrs.map(([n, v]) => `[${n}="${v}"]`).join("") + states.map((s) => `:${s}`).join("")]
      : ["--tag", tag, ...classes.flatMap((c) => ["--class", c]), ...attrs.flatMap(([n, v]) => ["--attr", `${n}=${v}`])],
  );

const pages = Array.from({ length: 12 }, () => {
  value = 0;
  // The container of every element that is asked about.
  const css = "body { container: page / size; margin: 0; width: 800px; height: 600px }\n";
  return { css: css + Array.from({ length: 14 }, rule).join("\n"), body: node(2) };
});
const properties = ["order", "scroll-margin-left", "scroll-margin-top"];
const exe = `${root}target/release/ubis${process.platform === "win32" ? ".exe" : ""}`;
const dir = `${root}target/tmp/explain-${first}/`;

const window = { width: 800, height: 600 };
const boxes = ["width: 800px", "width: 50em", "height: 600px", "page width: 800px", "page height: 600px"];
const known = ["display: grid", "not display: nope", "selector(a > b)"];
const situation = ["screen", "width: 800px", "height: 600px", "prefers-color-scheme: light", "prefers-reduced-motion: no-preference"];

/** One element is hovered and one is focused, the same in every browser. */
const interact = async (page, i) => {
  await page.setViewportSize(window);
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "no-preference" });
  await page.mouse.move(1, 1);
  await page.evaluate((i) => {
    const all = [...document.querySelectorAll("body *")];
    const over = all[(i * 7) % all.length];
    over.setAttribute("style", "position: fixed; inset: 0; width: 800px; height: 600px; z-index: 9; box-sizing: border-box; margin: 0");
    all.filter((e) => e.matches("button, input, a[href]") && !e.matches(":disabled"))[i % 3]?.focus();
  }, i);
  await page.mouse.move(400, 300);
  await page.waitForTimeout(30);
};

/** A third of the pages is asked about without saying what happens to them. */
const stated = ({ i, line, whole }) => {
  if (i % 3 === 0) return [];
  const states = whole ? ["none", ...line.others] : line[0].states.length ? line[0].states : ["none"];
  const all = (option, list) => list.flatMap((x) => [option, x]);
  return [...all("--state", states), ...all("--media", situation), ...all("--container", boxes), ...all("--supports", known)];
};

/** Asked once, because the pages are the same in every browser. */
let answers;
mkdirSync(dir, { recursive: true });
const ask = async (page) => {
  const jobs = [];
  for (const [i, { css, body }] of pages.entries()) {
    writeFileSync(`${dir}${i}.css`, css);
    await page.setContent(`<!doctype html><html><body>${body}</body></html>`);
    await interact(page, i);
    const { lines, paths, html, others } = await page.evaluate(() => {
      const path = (e) => {
        const up = [];
        for (let x = e; x.parentElement; x = x.parentElement) up.unshift(`:nth-child(${[...x.parentElement.children].indexOf(x) + 1})`);
        return ["html", ...up].join(" > ");
      };
      const all = [...document.querySelectorAll("body *")];
      const over = all.filter((e) => e.matches(":hover")).at(-1);
      const focused = document.querySelector(":focus");
      return {
        html: document.documentElement.outerHTML,
        paths: all.map(path),
        others: [over && `${path(over)}:hover`, focused && `${path(focused)}:focus`].filter(Boolean),
        lines: [...document.querySelectorAll("body *")].map((e) => {
        const line = [];
        for (let x = e; x; x = x.parentElement)
          line.push({ tag: x.localName, classes: [...x.classList], attrs: [...x.attributes].filter((a) => a.name !== "class" && a.name !== "style").map((a) => [a.name, a.value]), states: ["hover", "focus", "focus-within"].filter((s) => x.matches(`:${s}`)) });
        return line;
      }),
      };
    });
    writeFileSync(`${dir}${i}.html`, html);
    for (const [n, line] of lines.entries())
      if (n < 9)
        for (const property of properties)
          for (const whole of [false, true]) jobs.push({ i, n, line: Object.assign([...line], { others }), property, whole, path: paths[n] });
  }
  const quote = (s) => `"${s.replaceAll('"', '\\"')}"`;
  const out = [];
  await Promise.all(
    Array.from({ length: 6 }, async () => {
      for (let job; (job = jobs.pop()); ) {
        const args = ["explain", "--css", `${dir}${job.i}.css`, ...(job.whole ? ["--html", `${dir}${job.i}.html`, "--select", job.path] : ["--exact", ...describe(job.line)]), ...stated(job), "--property", job.property, "--format", "json"];
        out.push({ ...job, ...JSON.parse((await sh([exe, ...args].map(quote).join(" "))).stdout) });
      }
    }),
  );
  return out;
};

each("answers hold", async (page, name) => {
  const all = await (answers ??= ask(page));
  const count = {};
  for (const [i, { css, body }] of pages.entries()) {
    await page.setContent(`<!doctype html><html><head><style>${css}</style></head><body>${body}</body></html>`);
    await page.waitForFunction(() => document.readyState === "complete");
    await interact(page, i);
    const mine = all.filter((a) => a.i === i);
    const real = await page.evaluate(
      (asked) =>
        asked.map(({ n, property, never }) => {
          const e = document.querySelectorAll("body *")[n];
          const wrong = never.filter((s) => { try { return e.matches(s); } catch { return false; } });
          return { value: parseInt(getComputedStyle(e).getPropertyValue(property)), wrong };
        }),
      mine.map((a) => ({
        n: a.n,
        property: a.property,
        // Nested selectors, scopes and pseudo-elements cannot be asked for like this.
        never: a.candidates.filter((c) => c.because === "its selector excludes this element" && !c.conditions.length && !/ \/ |::/.test(c.selector)).map((c) => c.selector),
      })),
    );
    for (const [k, a] of mine.entries()) {
      const what = `${name}, page ${i}, element ${a.n}${a.whole ? " in its page" : ""}, ${a.property}: ${real[k].value}\n${JSON.stringify(a, null, 1)}\n${css}\n${body}`;
      const group = a.whole ? (i % 3 ? "page and window" : "page") : "parents";
      count[group] ??= {};
      count[group][a.answer] = (count[group][a.answer] ?? 0) + 1;
      assert.deepEqual(real[k].wrong, [], what);
      const live = a.candidates.filter((c) => c.role.startsWith("wins"));
      const values = live.map((c) => parseInt(c.value));
      if (a.answer === "wins") assert.equal(real[k].value, values[0], what);
      if (a.answer === "unset") assert.equal(real[k].value, 0, what);
      if (a.answer === "depends") {
        if (live.at(-1)?.role !== "wins") values.push(0);
        assert(values.includes(real[k].value), what);
      }
    }
  }
  console.log(`# ${JSON.stringify(count)}`);
  const settled = ({ wins = 0, unset = 0, depends = 0, undecided = 0 }) => (wins + unset) / (wins + unset + depends + undecided);
  assert(settled(count.parents) > 0.25 && settled(count["page and window"]) > 0.6, JSON.stringify(count));
});

const source = readFileSync(`${root}crates/analysis/src/matching.rs`, "utf8");
const pseudos = /PSEUDOS: &str = "([^"]*)"/.exec(source)[1].replaceAll("\\", " ").trim().split(/\s+/);
const only = { disabled: "", enabled: "", checked: "", link: "", "any-link": "", required: "", "placeholder-shown": "" };

each("names and states are known", async (page) => {
  await page.setContent("<!doctype html><body>");
  const got = await page.evaluate(
    ({ pseudos, only }) => {
      const elements = "before after first-line first-letter marker selection placeholder backdrop file-selector-button part slotted cue".split(" ");
      const argument = { is: "a", where: "a", not: "a", has: "a", lang: "en", dir: "ltr", state: "a", part: "a", slotted: "a", "nth-child": "2n", "nth-last-child": "1", "nth-of-type": "2", "nth-last-of-type": "2" };
      const unknown = pseudos.filter((p) => {
        if (p === "host") return false; // only means something in a shadow tree
        const s = `:${elements.includes(p) ? ":" : ""}${p}${argument[p] ? `(${argument[p]})` : ""}`;
        return !CSS.supports(`selector(${s})`);
      });
      const tags = "a area article audio base button canvas data datalist details dialog div embed fieldset form h1 iframe img input label legend li link map menu meta meter object ol optgroup option output p picture progress script section select slot source span style summary svg table td template textarea video".split(" ");
      const hits = {};
      for (const state in only) {
        hits[state] = [];
        for (const t of tags)
          for (const type of ["", "checkbox", "text"])
            for (const on of [false, true]) {
              const e = document.createElement(t);
              if (type) e.setAttribute("type", type);
              if (on) for (const a of ["disabled", "checked", "selected", "href", "required", "placeholder"]) e.setAttribute(a, "x");
              document.body.append(e);
              if (e.matches(`:${state}`) && !hits[state].includes(t)) hits[state].push(t);
              e.remove();
            }
      }
      return { unknown, hits };
    },
    { pseudos, only },
  );
  assert.deepEqual(got.unknown, []);
  const controls = /CONTROLS: &\[&str\] = &\[([^\]]*)\]/s.exec(source)[1];
  for (const [state, tags] of Object.entries(got.hits)) {
    const list = new RegExp(`\\("${state}", (CONTROLS|&\\[[^\\]]*\\])`).exec(source)[1];
    const claimed = (list === "CONTROLS" ? controls : list).match(/(?<=")[a-z]+(?=")/g).sort();
    assert.deepEqual(tags.sort(), claimed, state);
  }
});

const mediaSource = readFileSync(`${root}crates/syntax/src/media.rs`, "utf8");
const table = /const FEATURES[^=]*= \[([\s\S]*?)\n\];/.exec(mediaSource)[1];
const features = [...table.matchAll(/"([a-z-]+)",\s*&\[([^\]]*)\],\s*"([a-z-]*)"/g)].map((m) => ({ name: m[1], values: m[2].match(/[a-z-]+/g), off: m[3] }));

each("media features have the values that are assumed", async (page) => {
  assert.equal(features.length, 8);
  const wrong = await page.evaluate((features) => {
    const on = (q) => matchMedia(q).matches;
    return features.flatMap(({ name, values, off }) => {
      const now = values.filter((v) => on(`(${name}: ${v})`));
      return [
        now.length !== 1 && `${name}: ${now.length} values at once`,
        ...values.map((v) => on(`(${name}: ${v})`) === on(`(not (${name}: ${v}))`) && `${name}: ${v} is not known`),
        on(`(${name})`) !== (now[0] !== off) && `(${name}) alone, with ${now[0]}`,
      ].filter(Boolean);
    });
  }, features);
  assert.deepEqual(wrong, []);
  await page.setViewportSize({ width: 800, height: 600 });
  assert(await page.evaluate(() => matchMedia("(width: 50em) and (width: 50rem) and (orientation: landscape)").matches));
});

const late = `@import "data:text/css,@layer two{.t{order:1}}";`;
const layers = "@layer one { .t { order: 2 } } @layer two { .t { order: 3 } }";
each("imports and the order of layers", async (page) => {
  // Where the import counts, the layers have no known order.
  for (const [css, want] of [
    [layers, "wins"],
    [`.x {} ${late} ${layers}`, "wins"],
    [`a.x > #y, * + b {} ${late} ${layers}`, "wins"],
    [`@media print {} ${late} ${layers}`, "wins"],
    [`@layer zero {} ${late} ${layers}`, "wins"],
    [`@font-face { } ${late} ${layers}`, "wins"],
    [`@layer one, two; ${late} ${layers}`, "wins"],
    [`${late} ${layers}`, "undecided"],
    [`@layer zero; ${late} ${layers}`, "undecided"],
    [`.x:nope {} ${late} ${layers}`, "undecided"],
  ]) {
    writeFileSync(`${dir}layers.css`, css);
    const { stdout } = await sh(`"${exe}" explain --css "${dir}layers.css" --exact --tag p --class t --property order --format json`);
    const e = JSON.parse(stdout);
    assert.equal(e.answer, want, css);
    await page.setContent(`<!doctype html><style>${css}</style><p class="t">x`);
    await page.waitForTimeout(50);
    const got = await page.locator("p").evaluate((e) => getComputedStyle(e).order);
    if (want === "wins") assert.equal(got, e.candidates[0].value, css);
    else assert.equal(got, "2", css); // the imported layer came first
  }
});
