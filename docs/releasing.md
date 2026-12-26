# Releasing

Version 0.1.1 is on npm and in the [releases](https://github.com/hexplus/ubis/releases) on GitHub.

| Package | What it is |
| --- | --- |
| `ubis-cli` | The command `ubis`. This is what people install |
| `vite-plugin-ubis` | The Vite plugin |
| `@hexplus/ubis-cli-<os>-<arch>` | Five packages with the program for one platform each. npm installs the one that fits |

The programs are in the scope `@hexplus` because npm refused `ubis-cli-win32-x64`: "Package name triggered spam detection".

## Steps

1. Set the version in `Cargo.toml`, `packages/cli/package.json` and `packages/vite/package.json`, and
   run `cargo check` to update `Cargo.lock`. Packing refuses versions that differ.
2. Push a tag such as `v0.1.0`. The workflow compiles five programs, packs them, unpacks and runs
   the packages on Windows, macOS and Linux, and attaches them to a **draft** release.
3. Publish the draft.
4. Download its packages with `gh release download <tag> --dir <packages>` and run `node tools/publish.mjs <packages>`. Do not
   run `npm publish <file>` yourself: npm shows everybody the full path of the file, with your user name if it is in there.
   A version cannot be published twice, so try the files first. They can take some minutes to appear; until then, npm shows
   a new package as version `0.0.0-stage`, or not at all.
5. Change what the documents say about releases: `README.md`, `llms.txt`, `docs/status.md` and this page.

If GitHub has no free machine with macOS, it cancels the job after 15 minutes. `gh run rerun <id> --failed` starts it again.

## The VS Code extension

It is not published. It needs a publisher on the Marketplace; `hexplus` in `editors/vscode/package.json` is a placeholder.
The workflow does not cover it, and it has a version of its own. `npm run package` in [editors/vscode](../editors/vscode)
makes the file to upload. It needs `ubis-cli` of a version that fits.

## By hand

```sh
node tools/pack.mjs <programs> <out>    # <programs>/<rust target>/ubis
node tools/try-packages.mjs <out>
```

Tried so far on Windows 11: packing and using the Windows program; compiling both Linux programs with
`rust-lld`; running the x64 one in Alpine, with the same output as on Windows. Not tried: the arm64
Linux program, and either macOS program made this way.
