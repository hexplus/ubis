// Conditions, keyframes and at-rules that Ubis says browsers do not understand: each of them is asked.
import assert from "node:assert/strict";
import { test } from "node:test";
import { engines, oracle, random, seed } from "./support.mjs";

const r = random(seed + 31);
const typo = (w) => {
  const i = r.int(w.length);
  return r.pick([w.slice(0, i) + w.slice(i + 1), w.slice(0, i) + r.pick([..."aeiost-"]) + w.slice(i)]);
};
const slip = (w) => (r.next() < 0.12 ? typo(w) : w);

// --- media and container queries -------------------------------------------
const names = "width min-width max-width height min-height aspect-ratio min-aspect-ratio orientation resolution min-resolution color min-color color-index monochrome grid hover any-hover pointer any-pointer prefers-color-scheme prefers-reduced-motion prefers-contrast prefers-reduced-transparency forced-colors scripting update overflow-block overflow-inline display-mode color-gamut dynamic-range inverted-colors scan device-width min-device-width prefers-reduced-data nav-controls inline-size min-block-size -webkit-min-device-pixel-ratio -webkit-device-pixel-ratio -moz-touch-enabled --own".split(" ");
const values = "0 1 2 -1 100 0px 1px 100px 40rem 1e3px 10% 2s 45deg 1/2 16/9 1.5/1 0/1 2dppx 96dpi 2x 1dpcm calc(1px+1em) var(--x) env(a) landscape portrait hover none fine coarse dark light reduce no-preference more less custom active enabled fast slow scroll paged standalone browser p3 srgb high standard banana 1px_2px 10foo".split(" ").map((v) => v.replace("_", " ").replace("+", " + "));
const op = () => r.pick(["<", ">", "<=", ">=", "=", "< ="]);
const feature = () => {
  const name = slip(r.pick(names));
  return r.pick([() => name, () => `${name}: ${slip(r.pick(values))}`, () => `${name}: ${r.pick(values)}`, () => `${name}: ${r.pick(values)}`, () => `${name} ${op()} ${r.pick(values)}`, () => `${r.pick(values)} ${op()} ${name}`, () => `${r.pick(values)} ${op()} ${name} ${op()} ${r.pick(values)}`, () => `${name} ${r.pick(values)}`, () => `${name}:`])();
};
const part = (depth) => (depth && r.next() < 0.2 ? `(${condition(depth - 1)})` : r.next() < 0.03 ? feature() : `(${feature()})`);
const condition = (depth) => {
  if (r.next() < 0.1) return `not ${part(depth)}`;
  const join = r.pick(["and", "and", "or"]);
  return r.some(1, r.pick([1, 1, 2, 3]), () => part(depth)).join(` ${r.next() < 0.04 ? r.pick(["and", "or", ",", "", "adn"]) : join} `).replace(/ {2}/g, " ");
};
const type = () => `${r.pick(["", "", "only ", "not "])}${slip(r.pick(["screen", "all", "print", "speech", "tty"]))}`;
const query = () => r.pick([() => condition(2), () => condition(1), type, () => `${type()} and ${condition(1)}`, () => `${type()} and(${feature()})`])();
const unique = (n, f) => [...new Set(Array.from({ length: n }, f))];
const media = unique(20_000, query).filter((q) => !q.includes(","));
const containers = unique(8000, () => r.pick(["", "", "c "]) + condition(2)).filter((q) => !q.includes(","));

// --- keyframes and other at-rules -------------------------------------------
const stop = () => r.pick(["from", "to", "0%", "50%", "100%", "100.5%", "-1%", "120%", "50", "0", "form", "FROM", "entry 10%", "cover 120%", "12.5%", "1px", "10% 20%", "calc(10%)", "'to'", "+5%", "1e1%"]);
const keyframes = unique(1500, () => r.some(1, 3, stop).join(", "));
const label = () => r.pick(["a", "b", "x-y", "none", "initial", "'a b'", "'none'", "1a", "", "a b", "--c", "unset", "NONE", "default", "a.b", "a. b", "a,b"]);
const property = () => {
  const some = (n, f) => (r.next() < n ? f() : "");
  const syntax = () => r.pick(["'*'", '"<length>"', '"<color>"', '"<lenght>"', '"<length>+"', '"<number> | auto"', '"<length-percentage>#"', "<length>", "'a | b'", "*", '"<transform-list>"', '"<url>"', '"<ident>"', "''"]);
  return `@property ${r.pick(["--a", "--b", "--c", "a", "", "--a --b", "--a, --b"])} { ${some(0.9, () => `syntax: ${syntax()};`)} ${some(0.9, () => `inherits: ${r.pick(["true", "false", "false", "maybe", "TRUE"])};`)} ${some(0.7, () => "initial-value: 0;")} }`;
};
const others = unique(1500, () =>
  r.pick([
    () => `@keyframes ${label()} { to { top: 0 } }`,
    () => `@layer ${label()} { a { top: 0 } }`,
    () => `@layer ${label()};`,
    property,
    property,
    property,
    () => `@supports ${r.pick(["(display: grid)", "display: grid", "(display)", "not (a: b)", "not (a: b) and (c: d)", "(a: b) or (c: d)", "(a: b) or (c: d) and (e: f)", "(a: b) and", "selector(:foo)", "((a: b))", "", "and (a: b)", "(a: b) and(c: d)", "font-tech(color-COLRv1)"])} { a { top: 0 } }`,
  ])(),
);
const inside = ["@keyframes a { to { top: 0 } }", "@font-face { font-family: a }", "@property --a { syntax: '*'; inherits: true }", "@page { margin: 0 }", "@layer a;", "@layer a { top: 0 }", "@layer { top: 0 }", "@media print { top: 0 }", "@counter-style a { symbols: a }", "@container (width > 1px) { top: 0 }", "@supports (a: b) { top: 0 }", "@scope { a { top: 0 } }", "@namespace url(a);", "@view-transition { navigation: auto }", "@position-try --a { top: 0 }", "@font-feature-values a { }", "@starting-style { top: 0 }"];

// One by one, because the same mistake is reported once for a stylesheet.
const judge = (lines) => oracle(lines.map((l) => ({ judge: l }))).map((found) => found[0]);
const wrong = {
  media: judge(media.map((q) => `@media ${q} { a { top: 0 } }`)),
  containers: judge(containers.map((q) => `@container ${q} { a { top: 0 } }`)),
  keyframes: judge(keyframes.map((k) => `@keyframes a { ${k} { top: 0 } }`)),
  others: judge(others),
  inside: judge(inside.map((i) => `.a { ${i} }`)),
};

/** Ubis says itself that WebKit applies what is before the mistake. */
const partly = (found) => found.notes.some((n) => n.startsWith("Safari ignores the rest"));

for (const [engine, type] of Object.entries(engines))
  test(`what follows a condition in parentheses (${engine})`, async () => {
    const forms = ["(A) adn (B)", "((A) adn (B))", "((A) foo)", "((A) (B))", "((A) and (B) foo)", "(((A) foo))", "(A) and ((B) foo)", "((A) and)", "((A) and (B) or (A))"];
    const kinds = { media: ["color", "min-width: 1px"], container: ["min-width: 1px", "width > 2px"], supports: ["color: red", "top: 0"] };
    const rules = Object.entries(kinds).flatMap(([at, [a, b]]) => forms.map((f) => `@${at} ${f.replaceAll("A", a).replaceAll("B", b)} { i { order: 1 } }`));
    const found = judge(rules);
    assert(found.every((f) => f?.code === "UB0011"));
    const browser = await type.launch();
    try {
      const page = await browser.newPage();
      await page.setContent("<!doctype html><div style='container-type: size; width: 90px; height: 50px'><i></i></div><style></style>");
      const applies = await page.evaluate((rules) => {
        const style = document.querySelector("style");
        return rules.map((rule) => ((style.textContent = rule), getComputedStyle(document.querySelector("i")).order === "1"));
      }, rules);
      for (const [i, rule] of rules.entries()) assert.equal(applies[i], engine === "webkit" && partly(found[i]), rule);
      assert.equal(found.filter(partly).length, 12);
    } finally {
      await browser.close();
    }
  });

for (const [engine, type] of Object.entries(engines))
  test(`conditions and at-rules (${engine}, seed ${seed})`, { timeout: 90_000 }, async () => {
    const browser = await type.launch();
    try {
      const page = await browser.newPage();
      await page.setContent("<!doctype html><div style='container: c / size; width: 90px; height: 50px'><i></i></div><style></style>");
      const real = await page.evaluate(
        ({ media, containers, keyframes, others, inside }) => {
          const style = document.querySelector("style");
          const inner = document.querySelector("i");
          const rules = (css) => ((style.textContent = css), [...style.sheet.cssRules]);
          // Is it true, or its opposite? Neither for what is not understood.
          // Next to something false it is false, so only one part can be asked for its opposite.
          const alone = (q) => !/ and | or |^not |\) /.test(q);
          const ask = (q) => matchMedia(q).matches;
          return {
            media: media.map((q) => ask(q) || (q.startsWith("(") && alone(q) && ask(`not (${q})`))),
            containers: containers.map((q) => {
              const name = q.startsWith("c ") ? "c " : "";
              const rest = q.slice(name.length);
              rules(`@container ${name}${rest} { i { order: 1 } } @container ${name}not (${rest}) { i { order: 2 } }`);
              return getComputedStyle(inner).order === "1" || (rest.startsWith("(") && alone(rest) && getComputedStyle(inner).order === "2");
            }),
            keyframes: keyframes.map((k) => rules(`@keyframes a { ${k} { top: 0 } }`)[0]?.cssRules.length === 1),
            others: others.map((o) => {
              const q = /^@supports (.*) \{ a/.exec(o)?.[1];
              if (rules(o).length !== 1) return false;
              // Kept in both cases, but without effect.
              if (q === "(display)") return CSS.supports(q);
              const name = /^@property (--\w).*initial-value/.exec(o)?.[1];
              return !name || getComputedStyle(inner).getPropertyValue(name) !== "";
            }),
            inside: inside.map((i) => (rules(`.a { ${i} }`)[0]?.cssRules.length ?? 0) > 0),
          };
        },
        { media, containers, keyframes, others, inside },
      );
      const lists = { media, containers, keyframes, others, inside };
      const told = [];
      for (const [kind, list] of Object.entries(lists)) {
        const failed = list.flatMap((q, i) => (wrong[kind][i] && real[kind][i] && !(engine === "webkit" && partly(wrong[kind][i])) && !((kind === "media" || kind === "containers") && / or |not /.test(q)) ? [`${q}\n    ${wrong[kind][i].message}`] : []));
        const missed = list.filter((q, i) => !wrong[kind][i] && !real[kind][i] && !(kind === "media" && !q.startsWith("(")));
        const count = wrong[kind].filter(Boolean).length;
        told.push(`${kind}: ${count} of ${list.length} reported, ${missed.length} missed${process.env.SHOW ? `\n  ${missed.slice(0, 25).join("\n  ")}` : ""}`);
        // Only what is written wrongly on purpose, or for one browser, may be left.
        assert(missed.length < list.length * 0.2, `${kind}: ${missed.length} of ${list.length} are not noticed`);
        assert.deepEqual(failed.slice(0, 12), [], `${kind}: ${failed.length} work in ${engine}`);
      }
      console.log(`# ${engine}\n#   ${told.join("\n#   ")}`);
    } finally {
      await browser.close();
    }
  });
