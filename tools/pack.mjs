// Makes the npm packages from compiled programs. Publishes nothing.
//
//   node tools/pack.mjs <programs> <out>
//
// <programs> holds one directory per Rust target, each with `ubis` or
// `ubis.exe`. Targets that are missing are left out, unless --all is given.
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const TARGETS = {
  "x86_64-pc-windows-msvc": { os: "win32", arch: "x64", cpu: ["x64", "arm64"] },
  "x86_64-apple-darwin": { os: "darwin", arch: "x64" },
  "aarch64-apple-darwin": { os: "darwin", arch: "arm64" },
  "x86_64-unknown-linux-musl": { os: "linux", arch: "x64" },
  "aarch64-unknown-linux-musl": { os: "linux", arch: "arm64" },
};

// npm takes names like `ubis-cli-win32-x64` for spam, unless they are in a scope.
const SCOPE = "@hexplus";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const all = args.includes("--all");
const [programs, out] = args.filter((a) => a !== "--all").map((a) => resolve(a));
if (!out) throw new Error("usage: node tools/pack.mjs <programs> <out> [--all]");

const version = /^version = "(.+)"$/m.exec(readFileSync(join(root, "Cargo.toml"), "utf8"))[1];
const work = mkdtempSync(join(tmpdir(), "ubis-pack-"));
mkdirSync(out, { recursive: true });

const pack = (dir, manifest) => {
  writeFileSync(join(dir, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  copyFileSync(join(root, "LICENSE"), join(dir, "LICENSE"));
  // One string with a shell, because npm is a script on Windows.
  const command = `npm pack --silent --pack-destination "${out}"`;
  console.log(execFileSync(command, { cwd: dir, shell: true, encoding: "utf8" }).trim());
};
const read = (name) => {
  const { private: _, ...manifest } = JSON.parse(readFileSync(join(root, "packages", name, "package.json"), "utf8"));
  if (manifest.version !== version) throw new Error(`packages/${name} is ${manifest.version}, Cargo.toml says ${version}`);
  return manifest;
};

try {
  const cli = read("cli");
  const optionalDependencies = {};
  for (const [target, { os, arch, cpu = [arch] }] of Object.entries(TARGETS)) {
    const program = os === "win32" ? "ubis.exe" : "ubis";
    const from = join(programs, target, program);
    if (!existsSync(from)) {
      if (all) throw new Error(`${from} is missing`);
      continue;
    }
    // It cannot mark a file as executable.
    if (process.platform === "win32" && os !== "win32") throw new Error(`pack ${target} on Linux or macOS`);
    const name = `${SCOPE}/${cli.name}-${os}-${arch}`;
    const dir = join(work, `${os}-${arch}`);
    mkdirSync(dir);
    copyFileSync(from, join(dir, program));
    // Lost when files pass through a workflow's artifacts.
    chmodSync(join(dir, program), 0o755);
    const { license, repository, homepage, bugs } = cli;
    const description = `The ubis program for ${os} ${arch}`;
    writeFileSync(join(dir, "README.md"), `# ${name}\n\n${description}. Install [${cli.name}](https://www.npmjs.com/package/${cli.name}), which picks it.\n`);
    pack(dir, { name, version, description, license, repository, homepage, bugs, os: [os], cpu, files: [program], publishConfig: { access: "public" } });
    optionalDependencies[name] = version;
  }
  if (!Object.keys(optionalDependencies).length) throw new Error(`no programs in ${programs}`);

  cpSync(join(root, "packages/cli"), join(work, "cli"), { recursive: true });
  pack(join(work, "cli"), { ...cli, optionalDependencies });

  const filter = (p) => !p.includes("node_modules");
  cpSync(join(root, "packages/vite"), join(work, "vite"), { recursive: true, filter });
  const vite = read("vite");
  // Not in the repository, where the examples would look for it.
  vite.peerDependencies[cli.name] = version;
  vite.peerDependenciesMeta = { [cli.name]: { optional: true } };
  pack(join(work, "vite"), vite);
} finally {
  rmSync(work, { recursive: true, force: true });
}
