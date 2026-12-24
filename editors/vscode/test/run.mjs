// Runs suite.cjs inside a real VS Code, which is downloaded once, and checks
// the grammar with the CSS grammar of that VS Code.
import assert from "node:assert/strict";
import { cpSync, existsSync, globSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { downloadAndUnzipVSCode, runTests } from "@vscode/test-electron";
import textmate from "vscode-textmate";
import oniguruma from "vscode-oniguruma";

const root = resolve(import.meta.dirname, "..");
const exe = process.platform === "win32" ? ".exe" : "";
const program =
  process.env.UBIS ??
  ["release", "debug"]
    .map((d) => resolve(root, `../../target/${d}/ubis${exe}`))
    .filter((p) => existsSync(p))
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
assert(program, "build ubis first: cargo build");

const code = await downloadAndUnzipVSCode({ cachePath: join(root, ".vscode-test") });

// --- grammar ---------------------------------------------------------------
const app = process.platform === "darwin" ? resolve(dirname(code), "..") : dirname(code);
const [css] = globSync("**/extensions/css/syntaxes/css.tmLanguage.json", { cwd: app });
const files = { "source.css": join(app, css), "source.css.ubis": join(root, "ubis.tmLanguage.json") };
const wasm = createRequire(import.meta.url).resolve("vscode-oniguruma/release/onig.wasm");
await oniguruma.loadWASM(readFileSync(wasm));
const registry = new textmate.Registry({
  onigLib: Promise.resolve({
    createOnigScanner: (p) => new oniguruma.OnigScanner(p),
    createOnigString: (s) => new oniguruma.OnigString(s),
  }),
  loadGrammar: async (scope) =>
    files[scope] ? textmate.parseRawGrammar(readFileSync(files[scope], "utf8"), files[scope]) : null,
});
const grammar = await registry.loadGrammar("source.css.ubis");
/** The innermost scope of each piece of text that is not only spaces. */
function scopes(text) {
  const out = [];
  let state = textmate.INITIAL;
  for (const line of text.split("\n")) {
    const r = grammar.tokenizeLine(line, state);
    state = r.ruleStack;
    for (const t of r.tokens) {
      const s = line.slice(t.startIndex, t.endIndex).trim();
      if (s) out.push([s, t.scopes.at(-1)]);
    }
  }
  return out;
}
const got = scopes(`@tokens color { --ink: #123; }
@recipe card {
  @axis tone(plain, danger) default(plain);
  @compose box;
  color: var(--ink);
  &:hover { color: red; }
  @variant tone(danger) { @slot title { color: blue; } }
  @media (width > 40rem) { display: grid; }
}
.after { color: green; }`);
const scope = (text, nth = 0) => got.filter((g) => g[0] === text)[nth]?.[1];
for (const d of ["recipe", "axis", "compose", "variant", "slot", "tokens"])
  assert.equal(scope(d), "keyword.control.at-rule.ubis.css", d);
assert.equal(scope("card"), "entity.other.attribute-name.class.css");
assert.equal(scope("tone"), "variable.parameter.axis.ubis.css");
assert.equal(scope("danger"), "support.constant.property-value.css");
for (let i = 0; i < 4; i++) assert.equal(scope("color", i + 1), "support.type.property-name.css", `color ${i}`);
for (const c of ["red", "blue", "green"]) assert.equal(scope(c), "support.constant.color.w3c-standard-color-name.css", c);
assert.equal(scope("grid"), "support.constant.property-value.css");
assert.equal(scope("after"), "entity.other.attribute-name.class.css");
console.log("grammar: ok");

// --- extension -------------------------------------------------------------
// Started from a terminal in VS Code, the new one must not mix with that one.
for (const k of Object.keys(process.env)) if (/^(VSCODE|ELECTRON)_/.test(k)) delete process.env[k];
const work = mkdtempSync(join(tmpdir(), "ubis-vscode-"));
try {
  const folder = join(work, "work space");
  cpSync(join(root, "test/workspace"), folder, { recursive: true });
  mkdirSync(join(folder, ".vscode"));
  writeFileSync(join(folder, ".vscode/settings.json"), JSON.stringify({ "ubis.path": program }));
  await runTests({
    vscodeExecutablePath: code,
    extensionDevelopmentPath: root,
    extensionTestsPath: join(root, "test/suite.cjs"),
    launchArgs: [
      folder,
      "--disable-extensions",
      "--disable-workspace-trust",
      "--skip-welcome",
      "--skip-release-notes",
      `--user-data-dir=${join(work, "user")}`,
    ],
  });
} finally {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
