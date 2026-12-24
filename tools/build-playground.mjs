// Builds the playground into playground/dist, a directory any web server can
// serve. Needs `rustup target add wasm32-wasip1` once.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const from = join(root, "playground");
const out = join(from, "dist");
const cargo = (args, cwd = root) => execFileSync("cargo", args, { cwd, stdio: "inherit" });

cargo(["build", "--locked", "--profile", "playground", "--target", "wasm32-wasip1", "-p", "ubis-playground"]);
const manifest = join(root, "Cargo.toml");
cargo(["run", "--release", "--locked", "--quiet", "--manifest-path", manifest, "-p", "ubis-cli", "--bin", "ubis", "--", "compile"], from);
cargo(["run", "--release", "--locked", "--quiet", "--manifest-path", manifest, "-p", "ubis-cli", "--bin", "ubis", "--", "check"], from);

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "generated"), { recursive: true });
for (const file of ["index.html", "main.js", "worker.js", "ubis.js", "examples.js", "generated/ubis.css"]) copyFileSync(join(from, file), join(out, file));
copyFileSync(join(root, "target/wasm32-wasip1/playground/ubis-playground.wasm"), join(out, "ubis.wasm"));
console.log(`built ${out}`);
