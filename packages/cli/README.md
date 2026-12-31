# ubis-cli

[Ubis](https://github.com/hexplus/ubis#readme) finds, explains, corrects and prevents problems in CSS, with any framework.
This is its command `ubis` as a prebuilt program, for projects without Rust. [Status](https://github.com/hexplus/ubis/blob/main/docs/status.md) says what is released and tested.

```sh
npm install --save-dev ubis-cli
npx ubis check                 # what is wrong in this project. Writes nothing
npx ubis fix --dry-run         # what can be corrected safely
npx ubis explain --html page.html --select "#save" --property color
```

It needs no configuration. Components with variants can be written as
[recipes](https://github.com/hexplus/ubis/blob/main/docs/language.md); `npx ubis init` writes a sample.

`vite-plugin-ubis` uses it when it is installed. Programs exist for Windows, macOS and Linux on x64,
and for macOS and Linux on arm64. Windows on arm64 runs the x64 program. The Linux programs are
static, so they do not depend on the distribution.

Each program is in a package of its own, such as `@hexplus/ubis-cli-linux-x64`, an optional dependency of this
one. [tools/pack.mjs](https://github.com/hexplus/ubis/blob/main/tools/pack.mjs) makes them all.
