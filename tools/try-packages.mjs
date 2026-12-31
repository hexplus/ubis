// Unpacks the packages made by pack.mjs into an empty project, as npm would,
// and uses them there. No network and no registry.
//
//   node tools/try-packages.mjs <packages>
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const from = resolve(process.argv[2]);
const dir = mkdtempSync(join(tmpdir(), "ubis-try-"));
try {
  const manifests = {};
  for (const file of readdirSync(from).filter((f) => f.endsWith(".tgz"))) {
    const unpacked = join(dir, "unpacked");
    mkdirSync(unpacked);
    // Without paths, because some versions of tar take `C:` for a host.
    execFileSync("tar", ["-xzf", "-", "--strip-components=1"], { cwd: unpacked, input: readFileSync(join(from, file)) });
    const manifest = JSON.parse(readFileSync(join(unpacked, "package.json"), "utf8"));
    const { name } = manifest;
    manifests[name] = manifest;
    // As npm names the file: `@a/b` is in `a-b-1.2.3.tgz`.
    assert.equal(file, `${name.replace("@", "").replace("/", "-")}-${manifest.version}.tgz`);
    // npm refuses to publish into a scope for everyone without being told.
    if (name.startsWith("@")) assert.equal(manifest.publishConfig.access, "public");
    const to = join(dir, "node_modules", name);
    mkdirSync(dirname(to), { recursive: true });
    renameSync(unpacked, to);
    assert.equal(manifests[name].private, undefined);
    // The registry shows these, and paths in the repository lead nowhere there.
    assert.ok(manifests[name].repository.url);
    assert.doesNotMatch(readFileSync(join(to, "README.md"), "utf8"), /\]\(\.|not published/i);
    readFileSync(join(to, "LICENSE"));
    // Leave only what npm would install here.
    const { os, cpu } = manifests[name];
    if ((os && !os.includes(process.platform)) || (cpu && !cpu.includes(process.arch))) rmSync(to, { recursive: true });
  }
  const { version, optionalDependencies } = manifests["ubis-cli"];
  const platforms = Object.keys(manifests).filter((n) => n.startsWith("@hexplus/ubis-cli-"));
  assert.deepEqual(Object.keys(optionalDependencies).sort(), platforms.sort());

  const bin = join(dir, "node_modules/ubis-cli/bin.js");
  const run = (...args) => spawnSync(process.execPath, [bin, ...args], { cwd: dir, encoding: "utf8" });
  assert.equal(run("--version").stdout.trim(), `ubis ${version}`);

  writeFileSync(join(dir, "a.ubis.css"), "@recipe a { top: 0 }");
  writeFileSync(join(dir, "ubis.config.json"), '{ "input": ["a.ubis.css"] }');
  assert.equal(run("check", "--input", "nothing.ubis.css").status, 2, "the exit code is passed on");

  // The plugin finds the program without being told.
  delete process.env.UBIS_BIN;
  const { default: ubis } = await import(pathToFileURL(join(dir, "node_modules/vite-plugin-ubis/index.js")));
  const plugin = ubis();
  const logger = { info() {}, warn: assert.fail, error: assert.fail };
  plugin.configResolved({ root: dir, command: "build", logger });
  await plugin.buildStart.call({ meta: {}, error: assert.fail });
  assert.match(readFileSync(join(dir, "generated/ubis.css"), "utf8"), /^\.a \{/);

  // Without a program there is a message, not a stack.
  for (const n of platforms) rmSync(join(dir, "node_modules", n), { recursive: true, force: true });
  const missing = run("--version");
  assert.equal(missing.status, 2);
  assert.match(missing.stderr, /^error: there is no ubis program here/);
  console.log(`ok: ${Object.keys(manifests).join(", ")}`);
} finally {
  rmSync(dir, { recursive: true, force: true });
}
