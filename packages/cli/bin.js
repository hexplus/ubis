#!/usr/bin/env node
"use strict";
const { spawn } = require("node:child_process");
const { binary, missing } = require("./index.js");

if (!binary) {
  console.error(`error: ${missing}`);
  process.exit(2);
}
const child = spawn(binary, process.argv.slice(2), { stdio: "inherit" });
// `ubis watch` must not outlive this process.
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(signal, () => child.kill(signal));
child.on("error", (e) => {
  console.error(`error: cannot run ${binary}: ${e.message}`);
  process.exit(2);
});
child.on("exit", (code, signal) => {
  if (!signal) process.exit(code);
  process.removeAllListeners(signal);
  process.kill(process.pid, signal);
});
