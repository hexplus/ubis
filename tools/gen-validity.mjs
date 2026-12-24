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
const words = [...new Set([...idents(webref), ...idents(tree)])].sort();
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

// The same for features of media and containers. The order is that of the
// constants in conditions.rs.
const TAKES = { number: "1", length: "1px", zero: "0", ratio: "1 / 2", resolution: "2dppx" };
const features = (name) => {
  const own = atRules.find((a) => a.name === `@${name}`).descriptors.map((d) => d.name).filter((n) => n !== "fallback");
  return [...own, ...own.flatMap((n) => ["min", "max"].map((m) => (n.startsWith("-webkit-") ? n.replace("-webkit-", `-webkit-${m}-`) : `${m}-${n}`)))];
};

const probe = ({ words, maybe, parts, pseudos, KINDS, TAKES, media, container }) => {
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
    const kinds = Object.keys(KINDS).filter((k) => KINDS[k].some(ok));
    const own = words.filter(ok);
    // What can stand next to something else.
    const near = [...Object.values(KINDS).flat(), ...own.slice(0, 12)].filter(ok).slice(0, 16);
    if (!near.includes("1px")) near.push("1px");
    const forms = near.flatMap((n) => [(w) => `${w} ${n}`, (w) => `${n} ${w}`, (w) => `${w} / ${n}`, (w) => `${n} / ${w}`, (w) => `${w}, ${n}`, (w) => `${n}, ${w}`]);
    const names = ok(free) || forms.some((f) => ok(f(free)));
    if (!names) for (const f of forms.slice(0, 24)) for (const w of parts) if (!partners.has(w) && ok(f(w))) partners.add(w);
    // A list of lengths in which a number never fits.
    const lengths = ok("1px 2px") && !["1 2px", "1px 1", "1 1", "1", "1px 1px 1", "1 1px 1px", "1px / 1", "1 / 1px"].some(ok);
    out[p] = { kinds, own, names, lengths };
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
  return { conditions, out, partners: [...partners], units, classes: after(":"), elements: after("::") };
};

const results = await Promise.all(
  [chromium, firefox, webkit].map(async (type) => {
    const browser = await type.launch();
    const page = await browser.newPage();
    const data = await page.evaluate(probe, { words, maybe, parts, pseudos, KINDS, TAKES, media: features("media"), container: features("container") });
    const label = `${type.name()} ${browser.version()}`;
    await browser.close();
    return { label, ...data };
  }),
);

const table = new Map();
for (const { out } of results)
  for (const [p, d] of Object.entries(out)) {
    const e = table.get(p) ?? { kinds: new Set(), own: new Set(), names: false, lengths: true };
    d.kinds.forEach((k) => e.kinds.add(k));
    d.own.forEach((w) => e.own.add(w));
    e.names ||= d.names;
    e.lengths &&= d.lengths;
    table.set(p, e);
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
  const flags = Object.keys(KINDS).reduce((n, k, i) => n | (e.kinds.has(k) ? 1 << i : 0), 0);
  const more = (e.names ? 1 << 10 : 0) | (e.lengths ? 1 << 11 : 0);
  return `    (${JSON.stringify(p)}, ${flags | more}, ${lists.indexOf(text)}),`;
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
const list = (name, doc, items) => `/// ${doc}\n#[rustfmt::skip]\npub static ${name}: &[&str] = &[${[...new Set(items)].sort(byName).map((i) => JSON.stringify(i)).join(", ")}];\n`;

writeFileSync(
  new URL("../crates/analysis/src/validity_data.rs", import.meta.url),
  `// @generated by tools/gen-validity.mjs. Do not edit.
// Sources: ${results.map((r) => r.label).join(", ")}; words from @webref/css ${JSON.parse(readFileSync(require.resolve("@webref/css/package.json"))).version} and css-tree ${JSON.parse(readFileSync(require.resolve("css-tree/package.json"))).version}.

/// Properties, what kinds of values they take (see \`validity.rs\`), and which
/// of [\`WORDS\`] has their keywords.
#[rustfmt::skip]
pub static PROPERTIES: &[(&str, u16, u16)] = &[
${rows.join("\n")}
];

/// Keywords, separated by spaces.
#[rustfmt::skip]
pub static WORDS: &[&str] = &[
${lists.map((l) => `    ${JSON.stringify(l)},`).join("\n")}
];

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
