// Findings in the output of real compilers have to name the place where the
// mistake is in the source. Every mistake has a name of its own here, so that
// its place is known.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { compile as tailwind, toSourceMap } from '@tailwindcss/node';
import less from 'less';
import { transform } from 'lightningcss';
import postcss from 'postcss';
import * as sass from 'sass';

const root = fileURLToPath(new URL('../..', import.meta.url));
const ubis = join(root, 'target/release', process.platform === 'win32' ? 'ubis.exe' : 'ubis');

const seed = Number(process.env.SEED ?? 20261224);
let state = seed;
const random = (n) => {
  state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff;
  return (state >> 8) % n;
};
const pick = (list) => list[random(list.length)];

let count = 0;
const mistake = () => `xq${(count++).toString(36)}z`;
const space = () => pick(['', ' ', '\n  ', '\n\n\t', ' /* é; } */ ', '\r\n  ']);

/** Declarations, some of them wrong, with `extra` things of the language. */
const body = (extra) =>
  Array.from({ length: 1 + random(4) }, () =>
    pick([
      () => `${space()}${mistake()}:${space()}${random(9)}px;`,
      () => `${space()}${mistake()}: "é𝒳" ;`,
      () => `${space()}color: red;`,
      ...extra,
    ])(),
  ).join('');
const nested = (extra, depth = 0) =>
  `${pick(['.a', '.é', '.a:hover', '.a > .b'])} {${body(extra)}${
    depth < 2 && random(2) ? `${space()}& ${nested(extra, depth + 1)}` : ''
  }${space()}}`;
const several = (n, f) => Array.from({ length: n }, f).join(pick(['\n', '\n\n', ' ']));

const scss = () =>
  `$c: red;\n@mixin m {${body([])}}\n@mixin n($x) { ${mistake()}: $x; }\n` +
  several(6, () =>
    pick([
      () =>
        nested([() => `${space()}@include m;`, () => '@include n(1px);', () => `${mistake()}: $c;`]),
      () => `@media (width > ${random(900)}px) { ${nested([])} }`,
      () => `// a comment\n@each $i in 1, 2 { .e#{$i} {${body([])}} }`,
    ])(),
  );
const lessText = () =>
  `@c: red;\n.m() {${body([])}}\n` +
  several(6, () =>
    pick([
      () => nested([() => `${space()}.m();`, () => `${mistake()}: @c;`]),
      () => `@media (min-width: ${random(900)}px) { ${nested([])} }`,
    ])(),
  );
const plain = () =>
  several(6, () => pick([() => nested([]), () => `@media (width > 5px) { ${nested([])} }`])());

/** Each gives the CSS and its map for a file. */
const compilers = {
  sass: ['scss', scss, (text, url) => sassWith(text, url, 'expanded')],
  'sass, compressed': ['scss', scss, (text, url) => sassWith(text, url, 'compressed')],
  less: [
    'less',
    lessText,
    async (text, url) => {
      const o = { filename: fileURLToPath(url), sourceMap: { outputSourceFiles: random(2) > 0 } };
      // The program `lessc` does this from the paths that it is given.
      o.sourceMap.sourceMapRootpath = '../src/';
      const { css, map } = await less.render(text, o);
      return [css, map];
    },
  ],
  postcss: [
    'css',
    plain,
    async (text, url) => {
      const from = fileURLToPath(url);
      const plugin = { postcssPlugin: 'x', Rule: (r) => void (r.selector += '') };
      const o = { from, to: join(dirname(from), '../out/x.css'), map: { inline: false } };
      const { css, map } = await postcss([plugin]).process(text, o);
      return [css, map.toString()];
    },
  ],
  lightningcss: [
    'css',
    plain,
    async (text, url) => {
      const o = { filename: fileURLToPath(url), code: Buffer.from(text), sourceMap: true };
      const { code, map } = transform({ ...o, minify: random(2) > 0, errorRecovery: true });
      return [code.toString(), map.toString()];
    },
  ],
  tailwind: [
    'css',
    () => `@layer base {\n${plain()}\n}\n@utility u {${body([])}}\n@tailwind utilities;`,
    async (text, url) => {
      const from = fileURLToPath(url);
      const c = await tailwind(text, { base: dirname(from), from, onDependency() {} });
      return [c.build(['u', 'hover:u']), toSourceMap(c.buildSourceMap()).raw];
    },
  ],
};

function sassWith(text, url, style) {
  const o = { url, style, sourceMap: true, sourceMapIncludeSources: random(2) > 0 };
  const { css, sourceMap } = sass.compileString(text, { ...o, logger: sass.Logger.silent });
  return [css, JSON.stringify(sourceMap)];
}

for (const [name, [kind, write, run]] of Object.entries(compilers)) {
  test(`places in the source, ${name} (seed ${seed})`, async (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'ubis-maps-'));
    try {
      let exact = 0;
      let near = 0;
      const files = new Map();
      mkdirSync(join(dir, 'src'));
      mkdirSync(join(dir, 'out'));
      for (let i = 0; i < 40; i++) {
        const text = write();
        const path = join(dir, 'src', `f${i}.${kind}`);
        writeFileSync(path, text);
        files.set(`src/f${i}.${kind}`, text);
        const [css, map] = await run(text, pathToFileURL(path));
        const clean = css.replace(/\/\*# sourceMappingURL.*?\*\//g, '');
        const inline = random(2) > 0;
        const address = inline
          ? `data:application/json;base64,${Buffer.from(map).toString('base64')}`
          : `f${i}.css.map`;
        writeFileSync(join(dir, 'out', `f${i}.css`), `${clean}\n/*# sourceMappingURL=${address} */`);
        // Paths in it are relative to where it is.
        if (!inline) writeFileSync(join(dir, 'out', `f${i}.css.map`), map);
      }
      const args = ['analyze', 'out', '--format', 'json'];
      const out = JSON.parse(execFileSync(ubis, args, { cwd: dir, maxBuffer: 1 << 28 }));
      let places = 0;
      for (const d of out.diagnostics) {
        const wrong = d.message.match(/`(xq\w+z)`/)?.[1];
        if (d.code !== 'UB0004' || !wrong) continue;
        for (const { origin } of d.locations) {
          places++;
          if (!origin) continue;
          const text = files.get(origin.file);
          assert.ok(text !== undefined, `${origin.file} is not a source`);
          const at = text.indexOf(wrong);
          const before = text.slice(0, at).split('\n');
          const line = before.length;
          const column = before.at(-1).length + 1;
          const said = `${wrong}: ${JSON.stringify(origin)}, not ${line}:${column}\n${text}`;
          if (origin.column === null) {
            near++;
            assert.ok(origin.line <= line, said);
          } else {
            exact++;
            assert.deepEqual([origin.line, origin.column], [line, column], said);
          }
        }
      }
      assert.ok(places > 100, `only ${places} places`);
      t.diagnostic(`${places} places: ${exact} exact, ${near} near, ${places - exact - near} unknown`);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
}
