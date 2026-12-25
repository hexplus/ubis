// `explain` must name the winner that browsers choose when `@scope` takes part.
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { test } from "node:test";
import { engines, root, ubis } from "./support.mjs";

const red = "color: red";
const blue = "color: blue";
const cases = [
  `@scope (.card) { .title { ${red} } } .title { ${blue} }`,
  `.title { ${blue} } @scope (.card) { .title { ${red} } }`,
  `@scope (.card) { .title { ${red} } } p.title { ${blue} }`,
  `@scope (.card) { & .title { ${red} } } .title { ${blue} }`,
  `@scope (.card) { & p { ${red} } } .title { ${blue} }`,
  `@scope (.card) { > .title { ${red} } } .title { ${blue} }`,
  `@scope (.card) { :scope p { ${red} } } .title { ${blue} }`,
  `@scope (.card) { :scope .title { ${red} } } .title.title { ${blue} }`,
  `@scope (.card) { .title { ${red} !important } } .title { ${blue} !important }`,
  `@layer a { @scope (.card) { .title { ${red} } } } .title { ${blue} }`,
  `.card { @scope (&) { .title { ${red} } } } .title { ${blue} }`,
  `.card { @scope (&) { .title { ${red} } } } .title.title { ${blue} }`,
];

// Every scoped rule applies here, so the strongest one shown has to win.
const claims = cases.map((css) => {
  mkdirSync(`${root}target/tmp`, { recursive: true });
  writeFileSync(`${root}target/tmp/scope.css`, css);
  const e = JSON.parse(ubis(["explain", "--css", "target/tmp/scope.css", "--tag", "p", "--class", "title", "--property", "color", "--format", "json"]));
  assert.equal(e.incomplete, false, css);
  assert.equal(e.candidates.length, 2, css);
  return e.candidates[0].value;
});

// Declarations directly in it are for the root. Browsers do not agree about
// those in a group, and then no answer may be certain.
const roots = [
  `@scope (.card) { ${red} } .card { ${blue} }`,
  `.card { ${blue} } @scope (.card) { ${red} }`,
  `div { ${blue} } @scope (.card) { ${red} }`,
  `* { ${blue} } @scope (.card) { ${red} }`,
  `@scope (.card) { ${red} } * { ${blue} }`,
  `@scope (.card) { :scope { ${red} } } * { ${blue} }`,
  `@scope (.card) { ${red} !important } .card { ${blue} }`,
  `@scope (.card) { ${red}; .title { ${blue} } }`,
  `@scope (.card) { @media all { ${red} } } * { ${blue} }`,
  `@scope (.card) { @supports (color: red) { ${red} } }`,
  `.card { @scope (&) { ${red} } } * { ${blue} }`,
  `.card { @scope (&) { @media all { ${red} } ${blue} } }`,
];
const answers = roots.map((css) => {
  writeFileSync(`${root}target/tmp/scope.css`, css);
  writeFileSync(`${root}target/tmp/scope.html`, `<html><body><div class="card"><p class="title">x</p></div></body></html>`);
  return JSON.parse(ubis(["explain", "--css", "target/tmp/scope.css", "--html", "target/tmp/scope.html", "--select", ".card", "--property", "color", "--format", "json"]));
});

test("declarations in a scope get an answer", () => {
  assert(answers.filter((a) => a.answer === "wins").length >= 9, answers.map((a) => a.answer).join(" "));
});

for (const [name, engine] of Object.entries(engines))
  test(`declarations in a scope count as in ${name}`, async () => {
    const browser = await engine.launch();
    const page = await browser.newPage();
    for (const [i, css] of roots.entries()) {
      if (answers[i].answer !== "wins") continue;
      await page.setContent(`<style>${css}</style><div class="card"><p class="title">x</p></div>`);
      const got = await page.locator(".card").evaluate((e) => getComputedStyle(e).color);
      assert.equal(got, { red: "rgb(255, 0, 0)", blue: "rgb(0, 0, 255)" }[answers[i].candidates[0].value], css);
    }
    await browser.close();
  });

for (const [name, engine] of Object.entries(engines))
  test(`scoped rules rank as in ${name}`, async () => {
    const browser = await engine.launch();
    const page = await browser.newPage();
    for (const [i, css] of cases.entries()) {
      await page.setContent(`<style>${css}</style><div class="card"><p class="title">x</p></div>`);
      const got = await page.locator("p").evaluate((e) => getComputedStyle(e).color);
      assert.equal(got, { red: "rgb(255, 0, 0)", blue: "rgb(0, 0, 255)" }[claims[i]], css);
    }
    await browser.close();
  });
