// Generates crates/analysis/src/grammar_data.rs: how the parts of a value go
// together, from the grammars of css-tree and the specifications. They are not
// always what browsers do. So three of them are asked about many values of each
// property, and where one accepts what the grammar does not, it is left out.
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(new URL("../tests/browser/package.json", import.meta.url));
const { chromium, firefox, webkit } = require("playwright");
const csstree = require("css-tree");

const webref = JSON.parse(readFileSync(require.resolve("@webref/css/css.json"), "utf8"));
const missing = webref.properties.filter((p) => p.value && !csstree.lexer.properties[p.name] && /^[a-z]/.test(p.name));
const { definitionSyntax } = csstree;
// What browsers take beyond the grammars, in properties that are used a lot.
const OURS = {
  overflow: "[ visible | hidden | clip | scroll | auto | overlay ]{1,2}",
  "grid-gap": "<'row-gap'> <'column-gap'>?",
  // One of them takes lists here.
  ...Object.fromEntries(["border", "border-block", "border-inline"].map((p) => [p, "[ <line-width> || <line-style> || <color> ]#"])),
  "font-family": "[ <string> | <ident>+ ]#",
  "word-spacing": "normal | <length-percentage>",
  // Which words go together is left to the reader.
  "vertical-align": "[ <ident> | <length-percentage> ]{1,2}",
  "white-space": "<ident>{1,4}",
  "background-clip": "[ <ident>{1,3} ]#",
  ...Object.fromEntries(["align-content", "align-items", "align-self", "justify-items", "justify-self"].map((p) => [p, "<ident>{1,3}"])),
  ...Object.fromEntries(["place-content", "place-items", "place-self"].map((p) => [p, "<ident>{1,6}"])),
  "tab-size": "<number [0,∞]> | <length [0,∞]>",
  // What is newer than the grammars.
  "container-type": "normal | [ [ size | inline-size ] || scroll-state || anchored ]",
  "scroll-marker-group": "none | [ [ before | after ] || [ links | tabs ] ]",
  "initial-letter": "normal | [ <number> && [ drop | raise ] ] | [ <number> <integer>? ]",
  "background-blend-mode": "[ <blend-mode> | plus-lighter ]#",
};
const known = (name) => definitionSyntax.generate(csstree.lexer.types[name].syntax);
const TYPES = {
  // One that is only for old browsers.
  "shape()": "shape( <any-value> )",
  "basic-shape": `${known("basic-shape")} | <shape()>`,
  "ellipse()": "ellipse( [ <length-percentage [0,∞]> | closest-side | farthest-side | closest-corner | farthest-corner ]{0,2} [ at <position> ]? )",
  "polygon()": "polygon( [ [ <'fill-rule'> || [ round <length [0,∞]> ] ] , ]? [ <length-percentage> <length-percentage> ]# )",
  "light-dark()": "light-dark( <any-value> )",
  image: `${known("image")} | <light-dark()>`,
  "layer-box": "<visual-box> | text | border-area",
  "bg-layer": known("bg-layer").replace("<visual-box> || <visual-box>", "<visual-box> || <layer-box>"),
  "final-bg-layer": known("final-bg-layer").replace("<visual-box> || <visual-box>", "<visual-box> || <layer-box>"),
  "counter-style": "<counter-style-name> | symbols( <any-value> )",
  "try-tactic": "flip-block || flip-inline || flip-start || flip-x || flip-y",
  "timeline-range-name": `${known("timeline-range-name")} | scroll`,
  "display-inside": `${known("display-inside")} | grid-lanes | math`,
};
// Less than nothing is no width or size.
const SIZES = {
  "line-width": "<length [0,∞]> | thin | medium | thick | hairline",
  "bg-size": "[ <length-percentage [0,∞]> | auto ]{1,2} | cover | contain",
};
const { lexer } = csstree.fork({ types: { ...SIZES, ...TYPES }, properties: { ...Object.fromEntries(missing.map((p) => [p.name, p.value])), ...OURS } });

// --- The trees, as numbered nodes. The names are those of `Node` in grammar.rs.

const nodes = [];
const numbers = new Map();
const add = (text) => {
  if (!numbers.has(text)) numbers.set(text, nodes.push(text) - 1);
  return numbers.get(text);
};
const quoted = JSON.stringify;
/** Matched by code, by what they are called in Rust. */
const BASIC = {
  number: "Number", integer: "Integer", length: "Length", percentage: "Percentage", time: "Time", angle: "Angle", flex: "Flex",
  resolution: "Resolution", string: "Str", ident: "Ident", "custom-ident": "Name", "dashed-ident": "Dashed", "custom-property-name": "Dashed",
  color: "Color", url: "Url", zero: "Zero",
};
/** Math can be wherever a number can; that is in the code, too. */
const MATH = /^(calc|min|max|clamp|round|mod|rem|sin|cos|tan|asin|acos|atan|atan2|pow|sqrt|hypot|log|exp|abs|sign)\(\)$/;
const types = [];
const typeNumbers = new Map();
const type = (kind, name, tree) => {
  const key = `${kind} ${name}`;
  if (!typeNumbers.has(key)) {
    typeNumbers.set(key, types.push(0) - 1);
    const n = typeNumbers.get(key);
    types[n] = node(tree);
  }
  return typeNumbers.get(key);
};
const list = (name, terms) => (terms.length === 1 ? terms[0] : add(`${name}(&[${terms.join(", ")}])`));
/** The terms of a sequence, in which `f(`, what is in it and `)` stand next to each other. */
const sequence = (terms) => {
  const out = [];
  for (let i = 0; i < terms.length; i++) {
    if (terms[i].type !== "Function") {
      out.push(node(terms[i]));
      continue;
    }
    const from = i + 1;
    let depth = 1;
    const closes = (t) => t.type === "Token" && t.value === ")";
    while (depth && ++i < terms.length) {
      const t = terms[i];
      if (t.type === "Function" || (t.type === "Token" && t.value === "(")) depth++;
      if (closes(t) || (t.type === "Multiplier" && closes(t.term))) depth--;
    }
    if (depth) throw new Error("open function");
    let f = add(`Function(${quoted(terms[from - 1].name.toLowerCase())}, ${sequence(terms.slice(from, i))})`);
    // In `f()#` the sign belongs to all of it.
    if (terms[i].type === "Multiplier") f = times(terms[i], f);
    out.push(f);
  }
  return list("Row", out);
};
const times = (m, term) => add(`Times(${term}, ${m.min}, ${m.max}, ${m.comma})`);
const node = (n) => {
  switch (n.type) {
    case "Group":
      if (n.combinator === " ") return sequence(n.terms);
      return list({ "|": "One", "||": "Some", "&&": "All" }[n.combinator], n.terms.map(node));
    case "Multiplier": return times(n, node(n.term));
    case "Keyword": return add(`Word(${quoted(n.name.toLowerCase())})`);
    case "Comma": return add("Comma");
    case "Token":
    case "String": {
      const sign = n.value.replace(/^['"](.+)['"]$/, "$1");
      return add(sign.length === 1 ? `Sign('${sign}')` : "Anything");
    }
    case "Property": return property(n.name);
    case "Type": {
      if (MATH.test(n.name)) return add("Anything");
      if (BASIC[n.name]) {
        const { min, max } = n.opts?.type === "Range" ? n.opts : {};
        const end = (x, other) => (typeof x === "number" ? `${x}.0` : other);
        return add(`Basic(Kind::${BASIC[n.name]}, ${end(min, "f64::MIN")}, ${end(max, "f64::MAX")})`);
      }
      const t = lexer.types[n.name];
      if (!t?.syntax) return add("Anything");
      return add(`Type(${type("type", n.name, t.syntax)})`);
    }
    default: throw new Error(n.type);
  }
};
const property = (name) => {
  const p = lexer.properties[name];
  return p?.syntax ? add(`Type(${type("property", name, p.syntax)})`) : add("Anything");
};

// --- Where the browsers agree.

let state = 1;
const random = (n) => {
  state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff;
  return (state >> 8) % n;
};
const pick = (l) => l[random(l.length)];
const words = (name) => {
  const out = new Set();
  const seen = new Set();
  const walk = (syntax) =>
    definitionSyntax.walk(syntax, (n) => {
      if (n.type === "Keyword" && n.name.length < 30) out.add(n.name);
      if ((n.type !== "Type" && n.type !== "Property") || seen.has(n.name) || n.name === "color" || MATH.test(n.name)) return;
      seen.add(n.name);
      const t = (n.type === "Type" ? lexer.types : lexer.properties)[n.name];
      if (t?.syntax) walk(t.syntax);
    });
  walk(lexer.properties[name].syntax);
  return [...out];
};
const PARTS = [
  "0", "1", "2", "-1", "1.5", ".5", "-.5", "400", "0px", "1px", "-2em", "1.5rem", "10%", "-5%", "0%", "1fr", "2s", "-10ms", "0s", "45deg", "-.5turn", "0deg", "2x",
  "red", "#fff", "currentcolor", "rgb(1 2 3)", "Canvas", '"a"', '"a b"', "url(a)", "banana", "--x", "auto", "none", "normal",
  "calc(1px + 2%)", "calc(1px + 2px)", "calc(2 * 3)", "min(1px, 2vw)", "calc(1deg * 2)", "calc(1s * 2)",
  "linear-gradient(red, blue)", "translate(1px)", "translate(1px, 2%)", "rotate(4deg)", "scale(1, 2)", "scale(50%)", "blur(2px)", "blur()", "opacity(50%)", "drop-shadow(1px 1px red)",
  "cubic-bezier(0, 0, 1, 1)", "steps(2, end)", "steps(3)", "fit-content(2px)", "minmax(1px, 1fr)", "repeat(2, 1fr)", "repeat(auto-fill, 1px)", "circle(1px)", "inset(1px round 2px)", "polygon(0 0, 1px 1px)",
  "[a]", "counter(a)", "counters(a, '.')", "/", ",", "/", ",",
];
// What random values hardly ever have. Math and other functions that can stand
// for any value are not here: grammar.rs knows them.
const NEW = [
  "polygon(round 5px, 0 0, 10px 10px)", "polygon(evenodd, 0 0, 10px 10px)", "polygon(evenodd round 5px, 0 0, 10px 10px)", "inline math", "after links", "size anchored", "ink",
  "shape(from 0 0, line to 1px 1px)", "ellipse(closest-side 20% at 30% 40%)", "ellipse(1px 2px)", "circle(closest-side at left 1px top 2px)", "light-dark(red, blue)", "light-dark(none, url(b.png))",
  'symbols("*" "†")', 'symbols(cyclic "*")', "linear-gradient(red, blue) border-box text", "flip-y flip-x", "flip-block flip-inline, flip-start", "--a flip-x", "scroll 10%", "scroll", "entry 10% exit 20%",
  "inline-size scroll-state", "size scroll-state", "2 drop", "2 raise", "2 1", "inline grid-lanes", "block grid-lanes", "inline flow-root list-item", "plus-lighter", "plus-lighter, multiply",
  "stretch", "1px stretch", "subgrid", "subgrid [a]", "masonry", "[a] 1px [b c] minmax(1px, 1fr) [d]", "span 2 / 3", "a 2 / span b", "contain-intrinsic-size", "auto 1px", "auto 1px auto 2px", "from-font", "under left", "over right",
  "conic-gradient(from 1deg at 1px 2px, red, blue 10deg)", "linear-gradient(in oklab to right, red, blue)", 'image-set("a" 1x, url(b) 2x type("image/png"))', "cross-fade(url(a), url(b), 50%)", "xywh(1px 2px 3px 4px round 5px)", "ray(45deg closest-side contain)",
  "10cqi", "1dvh 2lvh", "all 1s allow-discrete", "opacity 1s linear(0, 0.5 20%, 1) allow-discrete",
];
const names = Object.keys(lexer.properties).filter((n) => /^[a-z]/.test(n) && lexer.properties[n].syntax);
const asked = [];
for (const name of names) {
  const own = words(name);
  const piece = () => (own.length && random(2) ? pick(own) : pick(PARTS));
  const all = new Set([...NEW, ...PARTS, ...PARTS.map((p) => `${p} ${p}`), ...PARTS.map((p) => `${p}, ${p}`)]);
  for (let i = 0; i < 6000; i++) all.add(Array.from({ length: 2 + random(3) }, piece).join(" "));
  asked.push([name, [...all]]);
}
const accepted = new Map(names.map((n) => [n, new Set()]));
const versions = await Promise.all(
  [chromium, firefox, webkit].map(async (engine) => {
    const browser = await engine.launch();
    const page = await browser.newPage();
    const kept = await page.evaluate((asked) => asked.map(([p, list]) => list.filter((v) => CSS.supports(p, v))), asked);
    kept.forEach((list, i) => list.forEach((v) => accepted.get(names[i]).add(v)));
    const version = `${engine.name()} ${browser.version()}`;
    await browser.close();
    return version;
  }),
);
const wrong = [];
const right = [];
for (const name of names) {
  // Not words by themselves, nor what is left open at an end: grammar.rs does
  // not judge them either.
  const differs = [...accepted.get(name)].find((v) => !/^[a-z-]+$|^[,/]|[,/]$|(^|\s)-[a-z]/i.test(v) && !lexer.matchProperty(name, v).matched);
  if (differs) wrong.push(`${name}: ${differs}`);
  else if (accepted.get(name).size) right.push(name);
}
const roots = right.sort().map((n) => `    (${quoted(n)}, ${property(n)}),`);

writeFileSync(
  new URL("../crates/analysis/src/grammar_data.rs", import.meta.url),
  `// @generated by tools/gen-grammar.mjs. Do not edit.
// Sources: css-tree ${csstree.version}, @webref/css ${JSON.parse(readFileSync(require.resolve("@webref/css/package.json"))).version}; compared with ${versions.join(", ")}.

use crate::grammar::Kind;
use crate::grammar::Node::{self, *};

/// Properties, with the number of a node. Not those for which a browser takes
/// something else.
#[rustfmt::skip]
pub static ROOTS: &[(&str, u16)] = &[
${roots.join("\n")}
];

/// Nodes of what has a name, by number.
#[rustfmt::skip]
pub static TYPES: &[u16] = &[${types.join(", ")}];

#[rustfmt::skip]
pub static NODES: &[Node] = &[
${nodes.map((n) => `    ${n},`).join("\n")}
];
`,
);
console.log(`${right.length} properties, ${nodes.length} nodes, ${types.length} types; ${wrong.length} left out:`);
console.log(wrong.join("\n"));
