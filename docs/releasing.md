# Releasing

Nothing has been published yet.

## Before the first release

- Nobody has checked whether the npm names `ubis-cli`, `ubis-cli-<os>-<arch>` and `vite-plugin-ubis` are free.
  `npm view <name>` answers with an error 404 if one is. To choose others, change `packages/`, `tools/` and the
  documents.
- Run the [Release workflow](../.github/workflows/release.yml) by hand once. It has never run.
- The VS Code extension needs a publisher on the Marketplace. `hexplus` in
  `editors/vscode/package.json` is a placeholder.

## Steps

1. Set the version in `Cargo.toml`, `packages/cli/package.json` and `packages/vite/package.json`, and
   run `cargo check` to update `Cargo.lock`. Packing refuses versions that differ.
2. Push a tag such as `v0.1.0`. The workflow compiles five programs, packs them, unpacks and runs
   the packages on Windows, macOS and Linux, and attaches them to a **draft** release.
3. Publish the draft.
4. Download its packages and run `npm publish <file>` for each: the `ubis-cli-<os>-<arch>` ones first,
   then `ubis-cli`, then `vite-plugin-ubis`. A version cannot be published twice, so try the files first.
5. Change what the documents say about releases: `README.md`, `llms.txt`, `docs/status.md` and this page.

The workflow does not cover the VS Code extension, which has a version of its own. `npm run package` in
[editors/vscode](../editors/vscode) makes the file to upload. Publish it after `ubis-cli`, because it
needs that program.

## By hand

```sh
node tools/pack.mjs <programs> <out>    # <programs>/<rust target>/ubis
node tools/try-packages.mjs <out>
```

Tried so far on Windows 11: packing and using the Windows program; compiling both Linux programs with
`rust-lld`; running the x64 one in Alpine, with the same output as on Windows. Not tried: the arm64
Linux program, and either macOS program made this way.
