# ubis-cli

[Ubis](https://github.com/hexplus/ubis#readme) is a compiler and analyzer for CSS. This is its command `ubis` as a prebuilt
program, for projects without Rust. [Status](https://github.com/hexplus/ubis/blob/main/docs/status.md) says what is released and tested.

```sh
npm install --save-dev ubis-cli
npx ubis init                  # writes a configuration and a sample
npx ubis check --markup src    # checks the styles, and the classes in src
npx ubis compile               # writes generated/ubis.css
```

`vite-plugin-ubis` uses it when it is installed. Programs exist for Windows, macOS and Linux on x64,
and for macOS and Linux on arm64. Windows on arm64 runs the x64 program. The Linux programs are
static, so they do not depend on the distribution.

Each program is in a package of its own, such as `ubis-cli-linux-x64`, an optional dependency of this
one. [tools/pack.mjs](https://github.com/hexplus/ubis/blob/main/tools/pack.mjs) makes them all.
