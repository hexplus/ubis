import type { Plugin } from "vite";

export interface Options {
  /** Directory of `ubis.config.json`. Defaults to Vite's root. */
  cwd?: string;
  /**
   * The compiler: a command on the PATH, or a path relative to `cwd`.
   * Defaults to the one in the package `ubis-cli` if that is installed, and to
   * the command `ubis` otherwise. The environment variable `UBIS_BIN` overrides it.
   */
  binary?: string;
}

/** Everything about the output is configured in `ubis.config.json`. */
export default function ubis(options?: Options): Plugin;
