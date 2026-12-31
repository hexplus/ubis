// The same page with each build tool, minified as for production, in dist/.
// `npm run styles` has to come first: the tools take the CSS that Ubis wrote.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import rspack from "@rspack/core";
import cssnano from "cssnano";
import CssMinimizer from "css-minimizer-webpack-plugin";
import * as esbuild from "esbuild";
import MiniCssExtract from "mini-css-extract-plugin";
import postcss from "postcss";
import webpack from "webpack";

process.chdir(import.meta.dirname);
const dist = (tool) => join(import.meta.dirname, "dist", tool);

/** For webpack and Rspack. */
const pack = (tool, compile, Extract, minimizer) =>
  new Promise((done, fail) => {
    const config = {
      context: import.meta.dirname,
      mode: "production",
      devtool: "source-map",
      entry: { app: "./src/main.js" },
      output: { path: dist(tool), filename: "[name].js" },
      module: { rules: [{ test: /\.css$/, type: "javascript/auto", use: [Extract.loader, "css-loader"] }] },
      optimization: { minimizer },
      plugins: [new Extract()],
    };
    compile(config, (error, stats) => {
      if (error || stats.hasErrors()) fail(error ?? new Error(stats.toString("errors-only")));
      else done();
    });
  });

const tools = {
  webpack: () => pack("webpack", webpack, MiniCssExtract, ["...", new CssMinimizer()]),
  rspack: () =>
    pack("rspack", rspack.rspack ?? rspack, rspack.CssExtractRspackPlugin, [
      "...",
      new rspack.LightningCssMinimizerRspackPlugin(),
    ]),
  esbuild: () =>
    esbuild.build({
      entryPoints: { app: "src/main.js" },
      outdir: dist("esbuild"),
      bundle: true,
      format: "esm",
      minify: true,
      sourcemap: true,
      logLevel: "warning",
    }),
  // Without a bundler for the script, and with cssnano for the CSS.
  postcss: async () => {
    const from = "src/generated/ubis.css";
    const to = "dist/postcss/app.css";
    const map = { inline: false };
    const out = await postcss([cssnano()]).process(readFileSync(from), { from, to, map });
    mkdirSync("dist/postcss/generated", { recursive: true });
    writeFileSync(to, out.css);
    writeFileSync(`${to}.map`, out.map.toString());
    const script = readFileSync("src/main.js", "utf8").replace(/^import ".*\.css";\n/m, "");
    writeFileSync("dist/postcss/app.js", script);
    cpSync("src/generated/recipes.js", "dist/postcss/generated/recipes.js");
  },
};

rmSync("dist", { recursive: true, force: true });
for (const [tool, build] of Object.entries(tools)) {
  await build();
  cpSync("src/index.html", join(dist(tool), "index.html"));
}
