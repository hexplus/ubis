// The kernel's claims about selectors, checked against real engines:
// "yes" must come with an element both match, "no" must have no
// counterexample, and the predicted winner must be the computed one.
import assert from "node:assert/strict";
import { test } from "node:test";
import { engines, oracle, random, seed } from "./support.mjs";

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
