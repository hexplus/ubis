// The kernel's claims about selectors, checked against real engines:
// "yes" must come with an element both match, "no" must have no
// counterexample, and the predicted winner must be the computed one.
import assert from "node:assert/strict";
import { test } from "node:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { engines, oracle, random, seed, ubis } from "./support.mjs";

const PAIRS = 6000;
const DOMS = 60;
const r = random();
const attrs = ["data-x", "data-y"];
const values = ["a", "ab", "b", "a b", "a-b", ""];

function attribute() {
  const n = r.pick(attrs);
  if (r.next() < 0.2) return `[${n}]`;
  return `[${n}${r.pick(["=", "=", "=", "~=", "|=", "^=", "$=", "*="])}"${r.pick(values)}"${r.pick(["", "", "", " i"])}]`;
}
function compound(depth) {
  const parts = [r.pick(["", "", "", "p", "i", "*"])];
  for (let k = r.int(3); k >= 0; k--) {
    const t = r.next();
    if (t < 0.4) parts.push(`.${r.pick(["a", "b", "c"])}`);
    else if (t < 0.5) parts.push(`#${r.pick(["m", "n"])}`);
    else if (t < 0.75 || depth === 0) parts.push(attribute());
    else {
      const list = r.some(1, 2, () => (r.next() < 0.8 ? compound(depth - 1) : complex(depth - 1)));
      parts.push(`:${r.pick(["is", "where", "not", "not"])}(${list.join(", ")})`);
    }
  }
  return parts.join("");
}
function complex(depth) {
  let s = compound(depth);
  while (r.next() < 0.3) s += r.pick([" ", " > ", " + "]) + compound(depth);
  return s;
}

const pairs = Array.from({ length: PAIRS }, () => ({ a: complex(2), b: complex(2) }));
const answers = oracle(pairs);
const element = () => ({
  tag: r.pick(["p", "i", "div"]),
  id: r.pick([null, null, "m", "n"]),
  classes: ["a", "b", "c"].filter(() => r.next() < 0.5),
  attrs: Object.fromEntries(attrs.filter(() => r.next() < 0.6).map((n) => [n, r.pick(values)])),
});
const doms = Array.from({ length: DOMS }, () => r.some(12, 12, () => ({ up: r.int(3), ...element() })));

// What can follow a pseudo-element. `ubis check` says that a rule is dropped by
// all browsers (UB0007, certain), or, by saying that another class does nothing
// (UB5001), that none of them drops it.
const parts = ["before", "after", "marker", "placeholder", "selection", "first-line", "first-letter", "file-selector-button", "backdrop", "details-content", "slotted(p)", "part(a)", "view-transition-group(a)", "-webkit-scrollbar"].map((n) => `::${n}`);
const rest = ["", ".a", "[x]", "#a", ":hover", ":focus", ":active", ":focus-visible", ":first-child", ":not(:hover)", ":is(:hover)", ":is(.a)", ":where(:focus)", ":not(.a)", "::before", "::marker", ":hover::before", " a", "::part(b)", ":empty", ":dir(ltr)"];
const chains = [...parts.flatMap((p) => rest.map((x) => p + x)), ":not(::before)", ":is(::before)", ":has(::before)", ":before", ":marker", ":selection", ":first-line", ":placeholder"];
const said = (() => {
  const dir = mkdtempSync(join(tmpdir(), "ubis-chains-"));
  const line = (c, i) => `.x${i} { color: red } .y${i}, .y${i}${c} { color: tan }`;
  writeFileSync(join(dir, "a.css"), chains.map(line).join("\n"));
  writeFileSync(join(dir, "a.html"), chains.map((_, i) => `<p class="x${i} y${i}"></p>`).join("\n"));
  const { diagnostics } = JSON.parse(ubis(["check", ".", "--format", "json"], dir));
  rmSync(dir, { recursive: true, force: true });
  const lines = (code, more) => new Set(diagnostics.filter((d) => d.code === code && more(d)).flatMap((d) => d.locations.map((l) => l.line)));
  return { dropped: lines("UB0007", (d) => d.confidence !== "possible"), kept: new Set(diagnostics.filter((d) => d.code === "UB5001").map((d) => Number(/`x(\d+)`/.exec(d.message)[1]) + 1)) };
})();

test("something is said about what follows pseudo-elements", () => {
  assert(said.dropped.size > 50 && said.kept.size > 10, `${said.dropped.size} dropped, ${said.kept.size} kept`);
});

for (const [name, engine] of Object.entries(engines))
  test(`what follows a pseudo-element in ${name}`, async () => {
    const browser = await engine.launch();
    const page = await browser.newPage();
    // Not `CSS.supports`, which does not forgive what a rule may have in `:is()`.
    const taken = await page.evaluate((chains) => {
      const { sheet } = document.head.appendChild(document.createElement("style"));
      return chains.map((c) => {
        try {
          sheet.insertRule(`.y${c} {}`);
          return true;
        } catch {
          return false;
        }
      });
    }, chains);
    await browser.close();
    const wrong = chains.filter((_, i) => (taken[i] ? said.dropped : said.kept).has(i + 1));
    assert.deepEqual(wrong, []);
  });

test("the generator exercises every answer", () => {
  const n = (k) => answers.filter((a) => a.result === k).length;
  assert.equal(n("unparsed"), 0);
  for (const k of ["yes", "no", "unknown"]) assert.ok(n(k) > PAIRS / 30, `${k}: ${n(k)}`);
});

for (const [name, engine] of Object.entries(engines))
  test(`kernel agrees with ${name} (seed ${seed})`, async (t) => {
    const browser = await engine.launch();
    t.after(() => browser.close());
    const page = await browser.newPage();
    const { problems, checked } = await page.evaluate(
      ({ pairs, answers, doms }) => {
        const make = (d) => {
          const e = document.createElement(d.tag ?? "div");
          if (d.id != null) e.id = d.id;
          if (d.classes.length) e.className = d.classes.join(" ");
          for (const [k, v] of Object.entries(d.attrs)) e.setAttribute(k, v);
          return e;
        };
        const all = [];
        for (const dom of doms) {
          const host = document.body.appendChild(document.createElement("section"));
          let at = host;
          for (const d of dom) {
            for (let k = d.up; k > 0 && at !== host; k--) at = at.parentElement;
            at = at.appendChild(make(d));
            all.push(at);
          }
        }
        const stage = document.body.appendChild(document.createElement("section"));
        const style = document.head.appendChild(document.createElement("style"));
        const problems = [];
        const checked = { yes: 0, no: 0, winner: 0 };
        pairs.forEach(({ a, b }, i) => {
          const { result, witness, winner } = answers[i];
          const fail = (why) => problems.push({ a, b, why, witness });
          if (result === "no") {
            checked.no++;
            if (all.some((e) => e.matches(a) && e.matches(b))) fail("claimed disjoint");
          }
          if (result !== "yes") return;
          checked.yes++;
          stage.textContent = "";
          let e = stage;
          for (const d of witness) e = e.appendChild(make(d));
          if (!e.matches(a) || !e.matches(b)) return fail("witness does not match both");
          if (!winner) return;
          checked.winner++;
          style.textContent = `${a} { color: rgb(1, 1, 1) } ${b} { color: rgb(2, 2, 2) }`;
          const got = getComputedStyle(e).color === "rgb(1, 1, 1)" ? "a" : "b";
          if (got !== winner) fail(`predicted ${winner}, computed ${got}`);
        });
        return { problems: problems.slice(0, 5), checked };
      },
      { pairs, answers, doms },
    );
    t.diagnostic(JSON.stringify(checked));
    assert.deepEqual(problems, []);
    assert.ok(checked.winner > 500);
  });
