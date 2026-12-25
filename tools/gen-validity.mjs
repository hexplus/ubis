// Generates crates/analysis/src/validity_data.rs by asking real browsers which
// values each property takes. The words to try come from the specifications;
// the browsers decide. Everything is the union over engines, so that what is
// missing here is accepted by none of them.
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(new URL("../tests/browser/package.json", import.meta.url));
const { chromium, firefox, webkit } = require("playwright");

const webref = readFileSync(require.resolve("@webref/css/css.json"), "utf8");
const { types, properties, atrules } = require("css-tree/definition-syntax-data").default ?? require("css-tree/definition-syntax-data");
const tree = JSON.stringify([types, properties, atrules]);
const idents = (text) => new Set(text.toLowerCase().match(/[a-z](?:[a-z0-9-]*[a-z0-9])?/g).filter((w) => w.length < 40));
// Those of features and states that only one browser has, or that are in other
// specifications. The first is from an old draft, and WebKit still takes it.
const MORE = ["horizontal-bt", "window-controls-overlay", "borderless", "tabbed", "folded", "continuous", "window-inactive", "increment", "decrement", "double-button", "single-button", "no-button", "corner-present", "stretch", "grid-lanes", "masonry", "ink", "links", "tabs", "anchored"];
const words = [...new Set([...idents(webref), ...idents(tree), ...MORE])].sort();
// Words that can be part of a value, not those of explanations.
const syntaxes = JSON.stringify([Object.values(types), Object.values(properties)]);
const parts = [...new Set([...idents(syntaxes), ...idents(JSON.stringify(JSON.parse(webref), (k, v) => (k === "prose" || k === "href" ? undefined : v)))])];
const functions = [...new Set((webref + tree).toLowerCase().match(/(?<![a-z0-9_@:-])[a-z][a-z0-9-]*(?=\()/g))];
const { properties: named, atrules: atRules, selectors } = JSON.parse(webref);
// Sizes of viewports and containers are described in words only.
const maybe = [...words, "q", "s", ..."sld".split("").flatMap((a) => ["w", "h", "i", "b", "min", "max"].map((b) => `${a}v${b}`)), ...["w", "h", "i", "b", "min", "max"].map((b) => `cq${b}`), "rex", "rch", "rcap", "ric"];
const pseudos = [...words, ...selectors.map((s) => s.name.replace(/^:+|\(.*$/g, ""))].filter((w) => !w.startsWith("-"));
const specified = named.map((p) => p.name).filter((n) => /^[a-z][a-z-]*$/.test(n));

// One value of each kind that a declaration can consist of. The order is that
// of the constants in validity.rs.
const KINDS = {
  number: ["1", "2", "0.5", "-1", "16", "100", "400", "1000"],
  length: ["1px", "-1px", "100px"],
  percentage: ["1%", "-1%", "100%"],
  time: ["1s", "-1s"],
  angle: ["1deg", "-1deg", "0deg", "90deg"],
  flex: ["1fr"],
  color: ["#123456"],
  string: ['"a"', '"en"', '"liga"', '"ENG "', '"a b"'],
  url: ["url(a)", "url(#a)", 'url("a.svg")'],
  zero: ["0"],
};
// Functions by what they give, in the order of the constants, too. The names
// are in `GROUPS` in validity.rs.
const GROUPS = {
  colors: ["rgb(1 2 3)", "color-mix(in srgb, red, blue)"],
  images: ["linear-gradient(red, blue)", "radial-gradient(red, blue)", 'image-set("a" 1x)'],
  transforms: ["translate(1px)", "translate3d(1px, 1px, 1px)", "rotate(1deg)", "scale(2)", "skew(1deg)", "perspective(1px)"],
  filters: ["blur(1px)", "opacity(1)", "brightness(1)", "drop-shadow(1px 1px)"],
  easings: ["cubic-bezier(0, 0, 1, 1)", "steps(2)", "linear(0, 1)"],
  shapes: ["circle(1px)", "ellipse(1px 1px)", "inset(1px)", "polygon(0 0, 1px 1px)", 'path("M0 0L1 1")', "rect(1px, 1px, 1px, 1px)", "rect(1px 1px 1px 1px)"],
  tracks: ["minmax(1px, 1fr)", "repeat(2, 1px)", "fit-content(1px)"],
  counters: ["counter(a)", 'counters(a, "b")'],
};

// What the grammar in css-tree lets a value consist of, outside of
// parentheses. The browsers are only asked about some combinations, so this has
// to agree before a part is refused.
const written = { ...Object.fromEntries(named.filter((p) => p.value).map((p) => [p.name, p.value])), ...properties };
const { definitionSyntax } = require("css-tree");
const BASIC = {
  number: ["number", "zero"], integer: ["number", "zero"], length: ["length", "zero"], percentage: ["percentage"],
  "length-percentage": ["length", "zero", "percentage"], time: ["time"], angle: ["angle", "zero"], flex: ["flex"], string: ["string"],
  url: ["url"], "hex-color": ["color"], "custom-ident": ["name"], ident: ["name"], "dashed-ident": ["name"], "custom-property-name": ["name"],
};
const groupOf = (f) => Object.keys(GROUPS).filter((g) => GROUPS[g].some((v) => v.startsWith(`${f.toLowerCase()}(`)));
const ANY = { kinds: new Set([...Object.keys(KINDS), ...Object.keys(GROUPS)]), most: Infinity, row: Infinity, comma: true };
// `most` parts in all, `row` of them between two commas.
const grammar = (syntax, open = []) => {
  const one = (kinds) => ({ kinds: new Set(kinds), most: 1, row: 1, comma: false });
  const read = (node) => {
    switch (node.type) {
      case "Group": {
        const list = [];
        const rows = [0];
        let depth = 0;
        for (const t of node.terms) {
          const text = t.type === "Token" ? t.value : t.type === "Multiplier" && t.term.type === "Token" ? t.term.value : "";
          if (depth && text === ")") { depth--; continue; }
          if (!depth) {
            const x = read(t);
            list.push(x);
            if (text === ",") rows.push(0);
            else rows.push(rows.pop() + x.row);
          }
          if (t.type === "Function") depth++;
        }
        const most = list.map((x) => x.most);
        const either = node.combinator === "|";
        return {
          kinds: new Set(list.flatMap((x) => [...x.kinds])),
          most: either ? Math.max(0, ...most) : most.reduce((a, b) => a + b, 0),
          row: either ? Math.max(0, ...list.map((x) => x.row)) : Math.max(...rows),
          comma: rows.length > 1 || list.some((x) => x.comma),
        };
      }
      case "Multiplier": {
        const x = read(node.term);
        const times = (n) => (node.max === 0 ? Infinity : n * node.max);
        return { ...x, most: times(x.most), row: node.comma ? x.row : times(x.row), comma: x.comma || node.comma };
      }
      case "Function": return one(groupOf(node.name));
      case "Type": {
        if (node.name in BASIC) return one(BASIC[node.name]);
        // Everything about colors is left to the browsers.
        if (node.name === "color") return one(["color", "colors"]);
        return types[node.name] ? grammar(types[node.name], [...open, node.name]) : ANY;
      }
      case "Property": return written[node.name] ? grammar(written[node.name], [...open, node.name]) : ANY;
      case "Token": return { ...one([]), comma: node.value === "," };
      default: return one([]);
    }
  };
  // One that contains itself.
  if (new Set(open).size < open.length) return ANY;
  return read(definitionSyntax.parse(syntax));
};
written["scroll-marker-group"] = "none | [ [ before | after ] || [ links | tabs ] ]";
const grammars = new Map(Object.entries(written).map(([p, syntax]) => [p, grammar(syntax)]));

// The same for features of media and containers. The order is that of the
// constants in conditions.rs.
const TAKES = { number: "1", length: "1px", zero: "0", ratio: "1 / 2", resolution: "2dppx" };
const features = (name) => {
  const own = atRules.find((a) => a.name === `@${name}`).descriptors.map((d) => d.name).filter((n) => n !== "fallback");
  if (name === "media") own.push("device-posture", "-moz-device-pixel-ratio");
  return [...own, ...own.flatMap((n) => ["min", "max"].map((m) => (n.startsWith("-webkit-") ? n.replace("-webkit-", `-webkit-${m}-`) : `${m}-${n}`)))];
};

// One use of each function, to see which of them every browser has. Not of
// `paint()`, which Chromium only has on safe pages.
const CALLS = {
  color: ["rgb(1 2 3)", "rgba(1, 2, 3, 0.5)", "hsl(1 2% 3%)", "hsla(1, 2%, 3%, 0.5)", "hwb(1 2% 3%)", "lab(50% 1 1)", "lch(50% 1 1)", "oklab(0.5 0.1 0.1)", "oklch(0.5 0.1 1)", "color(srgb 1 1 1)", "color-mix(in srgb, red, blue)", "light-dark(red, blue)", "contrast-color(red)", "device-cmyk(0 0 0 0)", "alpha(from red / 0.5)"],
  width: ["var(--a)", "env(a, 1px)", "calc(1px + 1%)", "min(1px, 2px)", "max(1px, 2px)", "clamp(1px, 2px, 3px)", "round(1px, 2px)", "mod(5px, 2px)", "rem(5px, 2px)", "abs(1px)", "hypot(1px, 1px)", "calc-size(auto, size)", "anchor-size(width)", "attr(data-a type(<length>), 1px)", "random(1px, 2px)", "if(else: 1px)"],
  opacity: ["sign(1px)", "sin(1)", "cos(1)", "tan(1)", "sqrt(1)", "pow(1, 2)", "exp(1)", "log(2)", "progress(1, 0, 2)", "sibling-index()", "sibling-count()"],
  rotate: ["asin(1)", "acos(1)", "atan(1)", "atan2(1, 1)"],
  "background-image": ["url(a)", "src('a')", "linear-gradient(red, blue)", "radial-gradient(red, blue)", "conic-gradient(red, blue)", "repeating-linear-gradient(red, blue)", "repeating-radial-gradient(red, blue)", "repeating-conic-gradient(red, blue)", 'image-set("a" 1x)', "cross-fade(url(a), url(b), 50%)", "element(#a)", "image(red)"],
  transform: ["matrix(1, 0, 0, 1, 0, 0)", "matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)", "perspective(1px)", "translate(1px)", "translatex(1px)", "translatey(1px)", "translatez(1px)", "translate3d(1px, 1px, 1px)", "rotate(1deg)", "rotatex(1deg)", "rotatey(1deg)", "rotatez(1deg)", "rotate3d(1, 1, 1, 1deg)", "scale(2)", "scalex(2)", "scaley(2)", "scalez(2)", "scale3d(1, 1, 1)", "skew(1deg)", "skewx(1deg)", "skewy(1deg)"],
  filter: ["blur(1px)", "brightness(1)", "contrast(1)", "drop-shadow(1px 1px)", "grayscale(1)", "hue-rotate(1deg)", "invert(1)", "opacity(1)", "saturate(1)", "sepia(1)"],
  "transition-timing-function": ["cubic-bezier(0, 0, 1, 1)", "steps(2)", "linear(0, 1)"],
  "clip-path": ["circle(1px)", "ellipse(1px 1px)", "inset(1px)", "polygon(0 0, 1px 1px)", 'path("M0 0L1 1")', "rect(1px 1px 1px 1px)", "xywh(1px 1px 1px 1px)", "shape(from 0 0, line to 1px 1px)"],
  "grid-template-columns": ["fit-content(1px)", "minmax(1px, 1fr)", "repeat(2, 1px)"],
  content: ["counter(a)", 'counters(a, "b")', "attr(a)"],
  "offset-path": ["ray(1deg)"],
  "list-style-type": ['symbols("a")'],
  "animation-timeline": ["scroll()", "view()"],
  top: ["anchor(top)"],
};

// The same for at-rules.
const RULES = ["@media all {}", "@supports (color: red) {}", "@layer a;", "@container (width > 1px) {}", "@scope (a) {}", "@starting-style {}", "@property --a { syntax: '*'; inherits: false }", "@keyframes a {}", "@font-face {}", "@page {}", "@namespace url(a);", "@counter-style a { system: cyclic; symbols: 'a' }", "@font-feature-values a {}", "@font-palette-values --a {}", "@position-try --a {}", "@view-transition { navigation: auto }", "@function --a() { result: 1 }", "@custom-media --a (width > 1px);", "@color-profile --a { src: url(a) }", "@document url(a) {}", "@when media(all) {}", "@mixin --a {}"];

const probe = ({ words, maybe, parts, pseudos, KINDS, GROUPS, CALLS, RULES, TAKES, media, container }) => {
  const el = document.createElement("div");
  const names = new Set();
  for (const key in el.style) {
    if (typeof el.style[key] !== "string" || key === "cssText") continue;
    const n = key === "cssFloat" ? "float" : key.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
    names.add(/^(webkit|moz|ms)-/.test(n) ? "-" + n : n);
  }
  const free = "ubis-none-such";
  const out = {};
  const partners = new Set();
  for (const p of names) {
    const ok = (v) => CSS.supports(p, v);
    if (!ok("initial")) continue;
    const samples = { ...KINDS, ...GROUPS };
    const kinds = Object.keys(samples).filter((k) => samples[k].some(ok));
    const own = words.filter(ok);
    // What can stand next to something else.
    const near = [...Object.values(KINDS).flat(), ...own.slice(0, 12)].filter(ok).slice(0, 16);
    if (!near.includes("1px")) near.push("1px");
    const forms = near.flatMap((n) => [(w) => `${w} ${n}`, (w) => `${n} ${w}`, (w) => `${w} / ${n}`, (w) => `${n} / ${w}`, (w) => `${w}, ${n}`, (w) => `${n}, ${w}`]);
    const names = ok(free) || forms.some((f) => ok(f(free)));
    if (!names) for (const f of forms.slice(0, 24)) for (const w of parts) if (!partners.has(w) && ok(f(w))) partners.add(w);
    // Which kinds can be next to something else, and whether anything can.
    const beside = [...near, ...Object.values(GROUPS).flat().filter(ok), free];
    const joined = beside.flatMap((n) => [(w) => `${w} ${n}`, (w) => `${n} ${w}`, (w) => `${w} / ${n}`, (w) => `${n} / ${w}`, (w) => `${w}, ${n}`, (w) => `${n}, ${w}`]);
    const among = Object.keys(samples).filter((k) => samples[k].some((v) => joined.some((f) => ok(f(v)))));
    const some = names ? [free] : own.slice(0, 60);
    const several = among.length > 0 || some.some((w) => joined.some((f) => ok(f(w))) || some.some((x) => ok(`${w} ${x}`) || ok(`${w}, ${x}`)));
    const tested = [...Object.values(samples).flat(), ...some];
    const row = tested.some((w) => joined.some((f, i) => i % 6 < 4 && ok(f(w)))) || some.some((w) => some.some((x) => ok(`${w} ${x}`)));
    const comma = tested.some((w) => joined.some((f, i) => i % 6 > 3 && ok(f(w)))) || some.some((w) => some.some((x) => ok(`${w}, ${x}`)));
    out[p] = { kinds, own, names, among, several, row, comma };
  }
  // Which names a selector can have after one colon, and after two.
  const inside = ["", "(a)", "(2n)", "(ltr)", "(en)", "(*)", "(1)", "(select)"];
  const after = (colons) => pseudos.filter((n) => inside.some((i) => CSS.supports(`selector(${colons}${n}${i})`)));
  const units = maybe.filter((w) => ["width", "transition-duration", "rotate", "grid-template-rows"].some((p) => CSS.supports(p, `1${w}`)));
  // What is not understood is neither true nor false.
  document.body.innerHTML = "<div style='container-type: size; width: 9px; height: 9px'><i></i></div><style></style>";
  const [inner, style] = [document.querySelector("i"), document.querySelector("style")];
  const asked = {
    media: (q) => matchMedia(q).matches || matchMedia(`not (${q})`).matches,
    container: (q) => {
      style.textContent = `@container (${q}) { i { order: 1 } } @container not (${q}) { i { order: 2 } }`;
      return getComputedStyle(inner).order !== "0";
    },
  };
  const conditions = Object.fromEntries(
    Object.entries({ media, container }).map(([at, names]) => {
      const ok = asked[at];
      const list = names.map((n) => {
        const takes = Object.keys(TAKES).filter((k) => ok(`(${n}: ${TAKES[k]})`));
        if (ok(`(${n})`)) takes.push("alone");
        if (Object.values(TAKES).some((v) => ok(`(${n} > ${v})`))) takes.push("range");
        return [n, takes, takes.length ? words.filter((w) => ok(`(${n}: ${w})`)) : []];
      });
      return [at, list.filter((l) => l[1].length)];
    }),
  );
  const calls = Object.entries(CALLS).flatMap(([p, l]) => l.filter((v) => CSS.supports(p, v)).map((v) => v.split("(")[0]));
  const rules = RULES.filter((r) => {
    style.textContent = r;
    return style.sheet.cssRules.length > 0;
  }).map((r) => r.match(/@([a-z-]+)/)[1]);
  return { conditions, rules, out, partners: [...partners], units, calls, classes: after(":"), elements: after("::") };
};

const results = await Promise.all(
  [chromium, firefox, webkit].map(async (type) => {
    const browser = await type.launch();
    const page = await browser.newPage();
    const data = await page.evaluate(probe, { words, maybe, parts, pseudos, KINDS, GROUPS, CALLS, RULES, TAKES, media: features("media"), container: features("container") });
    const label = `${type.name()} ${browser.version()}`;
    await browser.close();
    return { label, ...data };
  }),
);

const table = new Map();
for (const { out } of results)
  for (const [p, d] of Object.entries(out)) {
    const e = table.get(p) ?? { kinds: new Set(), own: new Set(), names: false, among: new Set(), several: false, row: false, comma: false };
    d.kinds.forEach((k) => e.kinds.add(k));
    d.own.forEach((w) => e.own.add(w));
    e.names ||= d.names;
    d.among.forEach((k) => e.among.add(k));
    e.several ||= d.several;
    e.row ||= d.row;
    e.comma ||= d.comma;
    table.set(p, e);
  }
for (const [p, e] of table) {
  const says = grammars.get(p) ?? ANY;
  says.kinds.forEach((k) => e.among.add(k));
  e.several ||= says.most > 1;
  e.row ||= says.row > 1;
  e.comma ||= says.comma;
  e.names ||= says.kinds.has("name");
}
const every = [...table.values()].map((e) => e.own);
const wide = words.filter((w) => every.every((s) => s.has(w)));
const painted = [...table.values()].filter((e) => e.kinds.has("color") && !e.names).map((e) => e.own);
const colors = [...table.get("color").own].filter((w) => !wide.includes(w) && painted.every((s) => s.has(w)));
const known = new Set([...results.flatMap((r) => r.partners), ...idents(syntaxes)]);
// Some take any word as a name, which says nothing about it.
for (const e of table.values()) if (!e.names) e.own.forEach((w) => known.add(w));
// Not lengths, times or angles, but used in media queries and `image-set()`.
const units = new Set([...results.flatMap((r) => r.units), "dpi", "dpcm", "dppx", "x", "hz", "khz", "db", "st"]);

const byName = (a, b) => (a < b ? -1 : 1);
const lists = [];
const rows = [...table].sort((a, b) => byName(a[0], b[0])).map(([p, e]) => {
  const own = new Set(e.own);
  wide.forEach((w) => own.delete(w));
  if (e.kinds.has("color") && colors.every((c) => own.has(c))) colors.forEach((c) => own.delete(c));
  const text = e.names ? "" : [...own].sort(byName).join(" ");
  if (!lists.includes(text)) lists.push(text);
  const all = [...Object.keys(KINDS), ...Object.keys(GROUPS)];
  const flags = (set) => all.reduce((n, k, i) => n | (set.has(k) ? 1 << i : 0), 0);
  const names = e.names ? 1 << all.length : 0;
  return `    (${JSON.stringify(p)}, ${flags(e.kinds) | names}, ${e.several ? flags(e.among) | (1 << all.length) | (e.row ? 0 : 2 << all.length) | (e.comma ? 0 : 4 << all.length) : 0}, ${lists.indexOf(text)}),`;
});
const conditions = (at) => {
  const all = new Map();
  for (const [n, takes, own] of results.flatMap((r) => r.conditions[at])) {
    const e = all.get(n) ?? { takes: new Set(), own: new Set() };
    takes.forEach((t) => e.takes.add(t));
    own.forEach((w) => e.own.add(w));
    all.set(n, e);
  }
  const flags = (e) => [...Object.keys(TAKES), "alone", "range"].reduce((n, k, i) => n | (e.takes.has(k) ? 1 << i : 0), 0);
  return [...all].sort((a, b) => byName(a[0], b[0])).map(([n, e]) => `    (${JSON.stringify(n)}, ${flags(e)}, ${JSON.stringify([...e.own].sort(byName).join(" "))}),`).join("\n");
};
// What only some of the browsers take. Nothing is known of the kinds of parts.
const common = (of) => results.map((r) => new Set(of(r))).reduce((a, b) => new Set([...a].filter((x) => b.has(x))));
// The WebKit of Playwright is not all of Safari, and features can be off in the
// others. So a browser only counts as one that lacks something, for a report,
// if the data of MDN does not know better; for WebKit it has to agree.
const compat = require("@mdn/browser-compat-data");
const SHIPPED = ["chrome", "firefox", "safari"];
const numbers = (v) => v.replace("≤", "").split(".").map(Number);
const newer = (a, b) => {
  const [x, y] = [numbers(a), numbers(b)];
  return (x[0] - y[0] || (x[1] ?? 0) - (y[1] ?? 0)) > 0;
};
const currents = SHIPPED.map((b) => Object.entries(compat.browsers[b].releases).find(([, r]) => r.status === "current")[0]);
const missing = (i, feature) => {
  const support = feature?.__compat?.support[SHIPPED[i]];
  const list = [support ?? []].flat().filter((s) => s.version_added != null);
  if (!list.length) return i !== 2;
  return !list.some((s) => typeof s.version_added === "string" && s.version_added !== "preview" && !s.flags && !s.alternative_name && !s.prefix && !s.version_removed && !newer(s.version_added, currents[i]));
};
const { css } = compat;
const lacks = results.map((r, at) =>
  Object.keys(r.out).sort(byName).flatMap((p) => {
    const e = table.get(p);
    const seen = { kinds: new Set(results.flatMap((o) => o.out[p]?.kinds ?? [])), own: e.own };
    const kinds = [...seen.kinds].filter((k) => !r.out[p].kinds.includes(k));
    const own = [...seen.own].filter((w) => !r.out[p].own.includes(w)).sort(byName);
    const flags = [...Object.keys(KINDS), ...Object.keys(GROUPS)].reduce((n, k, i) => n | (kinds.includes(k) ? 1 << i : 0), 0);
    const sure = own.filter((w) => missing(at, css.properties[p]?.[w]));
    return flags || own.length ? [`        (${JSON.stringify(p)}, ${flags}, ${JSON.stringify(own.join(" "))}, ${sure.length === own.length ? "None" : `Some(${JSON.stringify(sure.join(" "))})`}),`] : [];
  }),
);
/** Names that some browser has, and as bits which of them do not. The upper bits are of those that MDN does not contradict. */
const some = (name, doc, of, known) => {
  const all = [...new Set(results.flatMap(of))].sort(byName);
  const bits = (n) => results.reduce((m, r, i) => m | (of(r).includes(n) ? 0 : (1 << i) | (missing(i, known(n)) ? 8 << i : 0)), 0);
  return `/// ${doc}\n#[rustfmt::skip]\npub static ${name}: &[(&str, u8)] = &[${all.filter(bits).map((n) => `(${JSON.stringify(n)}, ${bits(n)})`).join(", ")}];\n`;
};
const list = (name, doc, items) => `/// ${doc}\n#[rustfmt::skip]\npub static ${name}: &[&str] = &[${[...new Set(items)].sort(byName).map((i) => JSON.stringify(i)).join(", ")}];\n`;

writeFileSync(
  new URL("../crates/analysis/src/validity_data.rs", import.meta.url),
  `// @generated by tools/gen-validity.mjs. Do not edit.
// Sources: ${results.map((r) => r.label).join(", ")}; data from @webref/css ${JSON.parse(readFileSync(require.resolve("@webref/css/package.json"))).version}, css-tree ${JSON.parse(readFileSync(require.resolve("css-tree/package.json"))).version} and @mdn/browser-compat-data ${compat.__meta.version}.

/// Properties, what kinds of values they take (see \`validity.rs\`), what kinds
/// of parts a value of several has, or 0 if it has only one, and which of
/// [\`WORDS\`] has their keywords.
#[rustfmt::skip]
pub static PROPERTIES: &[(&str, u32, u32, u16)] = &[
${rows.join("\n")}
];

/// Keywords, separated by spaces.
#[rustfmt::skip]
pub static WORDS: &[&str] = &[
${lists.map((l) => `    ${JSON.stringify(l)},`).join("\n")}
];

/// The browsers that were asked. Their order is that of the bits below.
pub static BROWSERS: [&str; 3] = [${results.map((r) => JSON.stringify(r.label.replace(/^(\w+) (\d+)\.(\d+).*/, (_, n, a, b) => `${{ chromium: "Chromium", firefox: "Firefox", webkit: "WebKit" }[n]} ${n === "webkit" ? `${a}.${b}` : a}`))).join(", ")}];

/// What a browser does not take of a property: the property, kinds of values,
/// keywords, and which of them MDN does not contradict, if not all.
pub type Lack = (&'static str, u32, &'static str, Option<&'static str>);

/// By browser: kinds of values and keywords that it does not take and another
/// one does, for properties that it has.
#[rustfmt::skip]
pub static LACKS: [&[Lack]; 3] = [
${lacks.map((l) => `    &[\n${l.join("\n")}\n    ],`).join("\n")}
];

${some("SOME_PROPERTIES", "Properties that only some of the browsers have.", (r) => Object.keys(r.out), (n) => css.properties[n])}
${some("SOME_FUNCTIONS", "Functions that only some of the browsers have.", (r) => r.calls, (n) => css.types[n])}
${some("SOME_UNITS", "Units that only some of the browsers have.", (r) => r.units, () => undefined)}
${some("SOME_CLASSES", "Names after one colon that only some of the browsers know.", (r) => r.classes, (n) => css.selectors[n])}
${some("SOME_ELEMENTS", "Names after two colons that only some of the browsers know.", (r) => r.elements, (n) => css.selectors[n])}
${some("SOME_RULES", "At-rules that only some of the browsers know.", (r) => r.rules, (n) => css["at-rules"][n])}
${some("SOME_FEATURES", "Features of media queries that only some of the browsers know.", (r) => r.conditions.media.map((m) => m[0]), (n) => css["at-rules"].media[n])}
${list("EVERY_UNIT", "Units that all of the browsers have.", [...common((r) => r.units), "dpi", "dpcm", "dppx", "x"])}
${list("EVERY_FUNCTION", "Functions that all of the browsers have.", common((r) => r.calls))}
${list("WIDE", "Keywords of every property.", wide)}
${list("COLORS", "Keywords of every property that takes a color.", colors)}
${list("KNOWN", "Words that some property takes, perhaps only next to others.", known)}
${list("UNITS", "Units.", units)}
${list("FUNCTIONS", "Functions in the specifications, and in browsers before.", functions)}
${list("PSEUDO_CLASSES", "Names after one colon that a browser knows.", results.flatMap((r) => r.classes))}
${list("PSEUDO_ELEMENTS", "Names after two colons that a browser knows.", results.flatMap((r) => r.elements))}
${list("SPECIFIED_PSEUDOS", "Names after colons that a specification has, but none of the browsers.", selectors.map((s) => s.name.replace(/^:+|\(.*$/g, "")).filter((n) => /^[a-z]/.test(n) && !results.some((r) => r.classes.includes(n) || r.elements.includes(n))))}
${list("AT_RULES", "At-rules in the specifications, and in browsers before.", [...atRules.map((a) => a.name), ...Object.keys(atrules)].map((n) => n.replace("@", "")).filter((n) => !n.startsWith("-")))}
/// Features of media queries, what they take (see \`conditions.rs\`), and their
/// keywords.
#[rustfmt::skip]
pub static MEDIA: &[(&str, u16, &str)] = &[
${conditions("media")}
];

/// The same for \`@container\`.
#[rustfmt::skip]
pub static CONTAINER: &[(&str, u16, &str)] = &[
${conditions("container")}
];

${list("SPECIFIED_FEATURES", "Features of media queries that a specification has, but none of the browsers.", features("media").filter((n) => !results.some((r) => r.conditions.media.some((m) => m[0] === n))))}
${list("SPECIFIED", "Properties that a specification has, but none of the browsers.", specified.filter((n) => !table.has(n)))}`,
);
console.log(results.map((r) => `${r.label}: ${Object.keys(r.out).length}`).join("\n"));
console.log(`${table.size} properties, ${lists.length} lists, ${known.size} words, ${units.size} units, ${functions.length} functions`);
console.log("wide", wide.join(" "), "\nunits", [...units].join(" "));
