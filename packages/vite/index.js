// Runs the compiler when Vite starts and whenever an input changes. The output
// is ordinary files that the application imports, so Vite's own handling of
// CSS does the rest, hot updates included.
import { execFile } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve, sep } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const CONFIG = "ubis.config.json";

// Vite's watcher drops a change that follows another to the same file within
// 50 ms. So read inputs only after that time, when a further change is certain
// to be announced, and leave as much between two versions of the output.
const SETTLE = 60;

export default function ubis(options = {}) {
  let cwd = "";
  let binary = "";
  let dev = false;
  let log;
  let running;
  // What the last run read, imported files included.
  let read = [];

  /** One command; resolves to its findings and whether it succeeded. */
  const command = (name) =>
    new Promise((done, fail) => {
      execFile(binary, [name, "--format", "json"], { cwd, maxBuffer: 1 << 28 }, (error, stdout, stderr) => {
        if (error && typeof error.code !== "number") {
          const why = error.code === "ENOENT" ? "it was not found" : error.message;
          return fail(new Error(`cannot run the ubis compiler (${binary}): ${why}`));
        }
        // 1 means findings that fail the command; 2 has no report, only a message.
        if (error && error.code !== 1) return fail(new Error(stderr.trim().replace(/^error: /, "")));
        const { diagnostics, inputs } = JSON.parse(stdout);
        done({ ok: !error, diagnostics, inputs });
      });
    });

  /** Compile, then check markup if there is any. Reports; returns an error or null. */
  const run = async () => {
    try {
      const compiled = await command("compile");
      read = compiled.inputs.map((p) => resolve(cwd, p));
      print(compiled.diagnostics);
      if (!compiled.ok) return failure(compiled.diagnostics);
      if (!settings().markup?.length) return null;
      // `check` repeats what `compile` said.
      const known = new Set(compiled.diagnostics.map((d) => JSON.stringify(d)));
      const checked = await command("check");
      const markup = checked.diagnostics.filter((d) => !known.has(JSON.stringify(d)));
      print(markup);
      // While developing, the page still works, so the message is enough.
      return checked.ok || dev ? null : failure(markup);
    } catch (e) {
      log.error(`[ubis] ${e.message}`);
      return e;
    }
  };

  const print = (diagnostics) => {
    for (const d of diagnostics)
      ({ error: log.error, warning: log.warn, info: log.info })[d.severity](`[ubis] ${text(d)}`);
  };

  /** The first finding, in the form Vite's overlay and build errors take. */
  const failure = (diagnostics) => {
    const d = diagnostics.find((d) => d.severity === "error") ?? diagnostics.find((d) => d.severity === "warning");
    const { file, line, column } = d.locations[0];
    const id = resolve(cwd, file);
    return Object.assign(new Error(text(d)), { id, plugin: "ubis", loc: { file: id, line, column: column - 1 }, stack: "" });
  };

  const settings = () => {
    try {
      return JSON.parse(readFileSync(resolve(cwd, CONFIG), "utf8"));
    } catch {
      return {}; // the compiler explains what is wrong with it
    }
  };

  /** Everything the compiler reads, and where it writes. */
  const paths = () => {
    const s = settings();
    const inputs = [s.input, s.markup, s.externalCss].flat().filter((p) => typeof p === "string");
    return {
      inputs: [CONFIG, ...inputs].map((p) => resolve(cwd, p)),
      out: resolve(cwd, typeof s.outDir === "string" ? s.outDir : "generated"),
    };
  };

  return {
    name: "ubis",
    enforce: "pre",

    configResolved(config) {
      cwd = resolve(config.root, options.cwd ?? ".");
      const name = process.env.UBIS_BIN || options.binary || installed(cwd) || "ubis";
      binary = /[\\/]/.test(name) ? resolve(cwd, name) : name;
      dev = config.command === "serve";
      log = config.logger;
    },

    async buildStart() {
      if (dev) return;
      if (this.meta.watchMode) {
        // `vite build --watch`. Directories too, for files that appear.
        const { inputs, out } = paths();
        for (const file of inputs.flatMap((p) => tree(p, out))) this.addWatchFile(file);
      }
      // Once for all of a build's environments, such as client and server.
      running ??= run().finally(() => (running = undefined));
      const error = await running;
      if (this.meta.watchMode) for (const file of read) this.addWatchFile(file);
      if (error) this.error(error);
    },

    async configureServer(server) {
      let watched;
      const refresh = () => {
        watched = paths();
        server.watcher.add(watched.inputs);
      };
      // The output may lie inside a markup directory.
      const relevant = (file) =>
        !file.startsWith(watched.out + sep) &&
        (followed.has(file) || watched.inputs.some((i) => file === i || file.startsWith(i + sep)));

      const followed = new Set();
      // The message for the overlay, while there is a mistake.
      let shown = null;
      let timer;
      let queue = Promise.resolve();
      const schedule = () => {
        clearTimeout(timer);
        // Runs must not overlap.
        timer = setTimeout(() => (queue = queue.then(update).then(() => sleep(SETTLE))), SETTLE);
      };
      const update = async () => {
        refresh();
        const error = await run();
        // Files imported from elsewhere are watched from now on. They may have
        // changed since they were read, so look once more.
        const covered = (f) => followed.has(f) || watched.inputs.some((i) => f.startsWith(i + sep));
        const more = read.filter((f) => !covered(f));
        for (const f of more) followed.add(f);
        server.watcher.add(more);
        if (more.length) schedule();
        const failed = !!shown;
        shown = null;
        if (error) {
          const { message, id, loc, plugin } = error;
          shown = { type: "error", err: { message, stack: "", id, loc, plugin } };
          // Without a page, Vite would keep it for the next one, even if it
          // is corrected by then.
          if (server.ws.clients.size) server.ws.send(shown);
        } else if (failed) {
          // Takes the overlay away even if the output is what it was before.
          server.ws.send({ type: "update", updates: [] });
        }
      };
      // Pages that are opened or loaded again while there is a mistake.
      server.ws.on("connection", (socket) => {
        if (shown) socket.send(JSON.stringify(shown));
      });
      server.watcher.on("all", (_, file) => {
        if (relevant(resolve(file))) schedule();
      });
      server.httpServer?.on("close", () => clearTimeout(timer));
      // Before the first request, so that the imports exist.
      await (queue = update());
    },
  };
}

/** The program from the `ubis-cli` package, if the project has it. */
function installed(cwd) {
  try {
    return createRequire(join(cwd, CONFIG))("ubis-cli").binary;
  } catch {
    return null;
  }
}

/** A path and all below it that the compiler would look at. */
function tree(path, out) {
  if (path === out) return [];
  let entries = [];
  try {
    entries = readdirSync(path, { withFileTypes: true });
  } catch {
    // A file, or nothing yet.
  }
  const inside = entries.filter((e) => (e.isDirectory() || e.isFile()) && e.name !== "node_modules" && e.name[0] !== ".");
  return [path, ...inside.flatMap((e) => (e.isDirectory() ? tree(join(path, e.name), out) : [join(path, e.name)]))];
}

function text(d) {
  const [at, ...others] = d.locations.map((l) => `${l.file}:${l.line}:${l.column}`);
  const lines = [`${d.code}: ${d.message}`, `  at ${at}`, ...others.map((o) => `  and ${o}`)];
  for (const n of d.notes ?? []) lines.push(`  note: ${n}`);
  if (d.help) lines.push(`  help: ${d.help}`);
  return lines.join("\n");
}
