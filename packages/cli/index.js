// Finds the program in the package for this platform, of which npm installs
// only the one that fits.
"use strict";

const name = `@hexplus/ubis-cli-${process.platform}-${process.platform === "win32" ? "x64" : process.arch}`;

/** Path of the program, or null if there is none for this platform. */
exports.binary = null;
try {
  exports.binary = require.resolve(`${name}/ubis${process.platform === "win32" ? ".exe" : ""}`);
} catch {
  // Unsupported platform, or installed without optional dependencies.
}
exports.missing = `there is no ubis program here: the package ${name} is not installed. If this platform is supported, reinstall without omitting optional dependencies; otherwise build ubis with Cargo.`;
