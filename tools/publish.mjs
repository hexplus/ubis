// Publishes the packages of a release to npm, those that others need first.
// Asks npm for what it already has, so it can be started again after a failure.
//
//   node tools/publish.mjs <packages> [--dry-run]
//
// npm stores the full path of a file it publishes, and shows it to everybody:
// often with the name of a user. So the files are copied to a directory whose
// path says nothing. Unpacking them instead would lose on Windows that the
// programs for Linux and macOS are executable.
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readdirSync, realpathSync, rmSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { join, parse, resolve } from "node:path";

const args = process.argv.slice(2);
const dry = args.includes("--dry-run");
const from = args.find((a) => a !== "--dry-run");
if (!from) throw new Error("usage: node tools/publish.mjs <packages> [--dry-run]");

const last = ["ubis-cli-", "vite-plugin-ubis-"];
const rank = (file) => last.findIndex((name) => file.startsWith(name));
const files = readdirSync(resolve(from)).filter((f) => f.endsWith(".tgz")).sort((a, b) => rank(a) - rank(b));
if (files.length !== 7) throw new Error(`7 packages belong to a release, and ${from} has ${files.length}`);

// The temporary directory of Windows is inside that of the user.
const base = process.platform === "win32" ? parse(homedir()).root : "/tmp";
const dir = realpathSync(mkdtempSync(join(base, "ubis-npm-")));
// One string with a shell, because npm is a script on Windows.
const npm = (command, stdio) => spawnSync(`npm ${command}`, { cwd: dir, shell: true, encoding: "utf8", stdio });
try {
  if (dir.toLowerCase().includes(userInfo().username.toLowerCase())) throw new Error(`npm would show the user name in ${dir}`);
  for (const file of files) {
    const [, start, version] = /^(.+?)-(\d+\.\d+\.\d+.*)\.tgz$/.exec(file);
    const name = start.replace(/^hexplus-/, "@hexplus/");
    if (npm(`view ${name}@${version} version`, "pipe").stdout.trim() === version) {
      console.log(`${name} ${version} is there already`);
      continue;
    }
    copyFileSync(join(resolve(from), file), join(dir, file));
    // With the terminal, because npm can ask for a second factor.
    const { status } = npm(`publish ./${file} --access public${dry ? " --dry-run" : ""}`, "inherit");
    if (status) throw new Error(`npm did not publish ${file}`);
  }
} finally {
  rmSync(dir, { recursive: true, force: true });
}
