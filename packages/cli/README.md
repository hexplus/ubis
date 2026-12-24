# ubis-cli

The [ubis](../../README.md) command as a prebuilt program, for projects without Rust. Not published
yet.

```sh
npx ubis check --input styles --markup src
```

`vite-plugin-ubis` uses it when it is installed. Programs exist for Windows, macOS and Linux on x64,
and for macOS and Linux on arm64. Windows on arm64 runs the x64 program. The Linux programs are
static, so they do not depend on the distribution.

Each program is in a package of its own, such as `ubis-cli-linux-x64`, an optional dependency of this
one. [tools/pack.mjs](../../tools/pack.mjs) makes them all.
