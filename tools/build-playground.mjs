// Builds the playground into playground/dist, a directory any web server can
// serve. Needs `rustup target add wasm32-wasip1` once.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const from = join(root, "playground");
const out = join(from, "dist");
const cargo = (args, cwd = root, env = process.env) => execFileSync("cargo", args, { cwd, env, stdio: "inherit" });

// Rust writes the paths of source files into a program, for its error messages.
// Everyone can download this one, so it must not say who built it.
const flags = [...(process.env.RUSTFLAGS?.split(" ").filter(Boolean) ?? []), `--remap-path-prefix=${homedir()}=/build`, `--remap-path-prefix=${root}=/ubis`];
cargo(["build", "--locked", "--profile", "playground", "--target", "wasm32-wasip1", "-p", "ubis-playground"], root, { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") });
const program = join(root, "target/wasm32-wasip1/playground/ubis-playground.wasm");
const bytes = readFileSync(program);
for (const path of [homedir(), root]) if (bytes.includes(path)) throw new Error(`${program} names a directory of this computer: ${path}`);
const manifest = join(root, "Cargo.toml");
cargo(["run", "--release", "--locked", "--quiet", "--manifest-path", manifest, "-p", "ubis-cli", "--bin", "ubis", "--", "compile"], from);
cargo(["run", "--release", "--locked", "--quiet", "--manifest-path", manifest, "-p", "ubis-cli", "--bin", "ubis", "--", "check"], from);

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "generated"), { recursive: true });
for (const file of ["index.html", "main.js", "worker.js", "ubis.js", "examples.js", "generated/ubis.css"]) copyFileSync(join(from, file), join(out, file));
copyFileSync(program, join(out, "ubis.wasm"));
console.log(`built ${out}`);
