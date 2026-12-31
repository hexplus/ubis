// `prune` must never leave out a value that a component gets. Random projects of a few
// files are built with the real tools and run in a browser: properties, lists, state,
// tables in tables, slots of other files, and data that only exists at run time.
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { pathToFileURL } from "node:url";
import { engines, open, oracle, random, root, seed, serve, sh } from "./support.mjs";

const r = random();
const values = ["amber", "birch", "cedar", "dune", "ember", "fjord", "grove", "heath"];
// These arrive at run time only: their names are not in any file.
const outside = ["inlet", "jungle", "knoll"];
const every = [...values, ...outside, "undefined", "false", "true", "null"];
const css = `@recipe btn { @axis tone(plain, ${every.join(", ")}) default(plain); ${every.map((v) => `@variant tone(${v}) { color: red }`).join(" ")} }`;
const COUNT = Number(process.env.COUNT ?? 300);

const chance = (n) => r.int(n) === 0;
const text = () => `"${r.pick(values)}"`;
/** Whether data from outside may reach a class in this project. */
let wild = false;
/** Written, most of the time. */
const start = () => (wild && chance(14) ? "globalThis.data()" : text());

// What there is to use is given as code: strings, objects with a `tone`, and lists of them.
const string = (env, depth = 2) => {
  const s = () => string(env, depth - 1);
  if (wild && chance(60)) return "data()";
  if (!depth) return env.strings.length && r.int(3) ? r.pick(env.strings) : text();
  return r.pick([
    text,
    () => (env.strings.length ? r.pick(env.strings) : text()),
    () => (env.strings.length ? r.pick(env.strings) : text()),
    () => "T[key()]", () => "T.x", () => "pick(key())",
    () => `${object(env)}.tone`,
    () => `(on() ? ${s()} : ${s()})`,
    () => `(${s()} ?? ${s()})`,
    () => `rows.find((r) => r.tone === ${s()})?.tone`,
    () => `${list(env)}[0].tone`,
    () => `${object(env)}["tone"]`,
  ])();
};
const object = (env) => r.pick([
  () => (env.objects.length ? r.pick(env.objects) : "rows[0]"),
  () => (env.objects.length ? r.pick(env.objects) : "nested.x"),
  () => "rows[1]", () => "nested[key()]", () => "nested.y",
  () => `make(${string(env, 0)})`,
  () => `({ tone: ${string(env, 0)}, label: data() })`,
])();
const list = (env) => r.pick([
  () => "rows", () => "rows", () => "Object.values(nested)",
  () => "rows.filter((r) => r.label)",
  () => `[${object(env)}, ${object(env)}]`,
  () => `rows.map((r) => ({ ...r, tone: ${string({ strings: ["r.tone"], objects: ["r"] }, 1)} }))`,
  () => `rows.map((r) => r)`,
  () => `[...rows, ${object(env)}]`,
])();

const data = () => `export const T = { x: ${start()}, y: ${start()} };
export const rows = [{ tone: ${start()}, label: data() }, { tone: ${start()}, label: data() }];
export const nested = { x: { tone: ${start()}, label: data() }, y: { label: data(), tone: ${start()} } };
export ${r.pick([
  () => "function pick(k) { return T[k]; }",
  () => `const pick = (k) => T[k] ?? ${start()};`,
  () => `function pick(k) { if (k === "x") return ${start()}; return rows[1].tone; }`,
  () => `const pick = (k) => { const { [k]: found } = T; return found; };`,
])()}
export const make = ${r.pick(["(tone) => ({ tone, label: data() })", "(t) => { return { tone: t, label: t }; }"])};
`;
/** Something that changes a table. */
const mutation = () => {
  const s = () => (wild && r.int(2) ? "data()" : text());
  return r.pick([
    () => `T.x = ${s()};`,
    () => `rows[0].tone = ${s()};`,
    () => `rows.push({ tone: ${s()}, label: data() });`,
    () => `nested.x = { tone: ${s()} };`,
    () => `Object.assign(T, { y: ${s()} });`,
    () => `rows.forEach((r) => { r.tone = ${s()}; });`,
    () => `{ const m = nested[key()]; m.tone = ${s()}; }`,
    () => `{ const { x: m } = nested; m.tone = ${s()}; }`,
    () => `for (const m of rows) m.tone = ${s()};`,
    () => `for (const m of Object.values(nested)) { m.tone = ${s()}; }`,
    () => `{ const all = [...rows]; all[0].tone = ${s()}; }`,
    () => `{ const o = { a: nested.y }; o.a.tone = ${s()}; }`,
    () => (wild ? `change(${r.pick(["rows", "nested.y", "T"])});` : ""),
    () => `{ let m; m = rows.find((r) => r.label); m.tone = ${s()}; }`,
  ])();
};
const names = ["tone", "kind", "item"];
const more = [...names, "choose"];
const imports = (from) => {
  const used = ["T", "rows", "nested", "pick", "make"];
  return chance(4)
    ? `import * as all from "${from}";\nconst { ${used.join(", ")} } = all;`
    : `import { ${used.join(", ")} } from "${from}";`;
};

/** A few components, of which each can use those before it. */
const project = (framework, names) => {
  wild = r.int(2) === 0;
  const files = { "src/data.js": data() };
  const made = [];
  const count = 1 + r.int(3);
  for (let i = 0; i < count; i++) {
    const props = names.filter(() => r.int(3));
    const c = { name: `C${"ABC"[i]}`, props };
    framework.component(c, made, files);
    made.push(c);
  }
  framework.component({ name: "App", props: [], root: true }, made, files);
  return { files, wild };
};
const attributes = (c, env, print, spread) => {
  const out = [];
  for (const p of c.props) {
    if (chance(8)) continue;
    if (p === "choose") {
      if (env.set) out.push(print(p, env.setter ? r.pick([env.set, `(v) => ${env.set}(v)`]) : `(v) => { ${env.set} = v; }`));
      continue;
    }
    const value = p === "item" ? object(env) : string(env, 1);
    out.push(print(p, value));
  }
  if (c.props.includes("tone") && chance(5)) out.push(spread(object(env)));
  if (chance(4)) out.push(print("other", "data()"));
  return out.join(" ");
};

// ---------------------------------------------------------------------------
// React and Solid
// ---------------------------------------------------------------------------

const jsx = (solid) => {
  const cls = solid ? "class" : "className";
  const use1 = (c, env) => {
    const attrs = attributes(c, env, (p, v) => (/^"\w+"$/.test(v) && r.int(2) ? `${p}=${v}` : `${p}={${v}}`), (o) => `{...${o}}`);
    return `<${c.name} ${attrs} />`;
  };
  const node = (env, made, depth) => {
    const s = () => string(env);
    const inner = (more) => node({ ...env, strings: [...env.strings, ...(more.strings ?? [])], objects: [...env.objects, ...(more.objects ?? [])] }, made, depth - 1);
    const flat = [
      () => `<b ${cls}={classes("btn", { tone: ${s()} })}>a</b>`,
      () => `<b ${cls}={\`btn \${${s()}}\`}>a</b>`,
      () => `<b ${cls}={"btn " + ${s()}}>a</b>`,
      () => `<b ${cls}={["btn", on() && ${s()}].filter(Boolean).join(" ")}>a</b>`,
      () => `<b ${cls}={on() ? "btn" : \`btn \${${s()}}\`} id={data()}>it's a tone</b>`,
      () => (env.rest ? `<b ${cls}="btn" {...${env.rest}}>a</b>` : flat[0]()),
      () => (env.set ? `<i onClick={() => ${env.set}(${string(env, 1)})}>c</i>` : flat[1]()),
      () => (env.choose ? `<i onClick={() => ${env.choose}?.(${string(env, 1)})}>c</i>` : flat[0]()),
      () => (env.set ? `<i onClick={() => ${env.set}((s) => (s === "amber" ? ${string(env, 0)} : s))}>c</i>` : flat[1]()),
    ];
    const component = () => {
      if (!made.length) return r.pick(flat)();
      return use1(r.pick(made), env);
    };
    if (!depth) return r.pick([...flat, component])();
    return r.pick([
      ...flat, component, component, component, component,
      () => `<div>{${list(env)}.map((r) => ${inner({ objects: ["r"] })})}</div>`,
      () => `<div>{${list(env)}.map(({ tone, label }, i) => ${inner({ strings: ["tone"] })})}</div>`,
      () => `<div>{[${s()}, ${s()}].map((t) => ${inner({ strings: ["t"] })})}</div>`,
      () => `<div>{Object.entries(T).map(([k, v]) => ${inner({ strings: ["v"] })})}</div>`,
      () => `<div>{Object.entries(nested).map(([k, { tone }]) => ${inner({ strings: ["tone"] })})}</div>`,
      () => (solid ? `<For each={${list(env)}}>{(r) => ${inner({ objects: ["r"] })}}</For>` : `<div>{on() && ${inner({})}}</div>`),
      () => `<div>${inner({})}${inner({})}</div>`,
    ])();
  };
  const component = (c, made, files) => {
    const env = { strings: [], objects: [], rest: null, set: null };
    let head = "()";
    const lines = [];
    const use = (p, code) => (p === "choose" ? (env.choose = code) : env[p === "item" ? "objects" : "strings"].push(code));
    if (c.props.length) {
      const style = solid ? r.pick(["props", "split", "merge", "props"]) : r.pick(["pattern", "pattern", "props", "inner"]);
      if (style === "props") {
        head = "(props)";
        c.props.forEach((p) => use(p, `props.${p}`));
        if (chance(3)) env.rest = "props";
      } else if (style === "split") {
        head = "(props)";
        lines.push(`const [own, rest] = splitProps(props, [${c.props.map((p) => `"${p}"`)}]);`);
        c.props.forEach((p) => use(p, `own.${p}`));
        if (chance(3)) env.rest = "rest";
      } else if (style === "merge") {
        head = "(props)";
        lines.push(`const merged = mergeProps({ ${c.props.filter((p) => p === "tone" || p === "kind").map((p) => `${p}: ${start()}`)} }, props);`);
        c.props.forEach((p) => use(p, `merged.${p}`));
      } else {
        const parts = c.props.map((p) => {
          if (p === "item") {
            const how = r.int(3);
            if (how === 0) return use("tone", "inside"), "item: { tone: inside, label } = {}";
            return use(p, "item"), chance(2) ? "item = nested.x" : "item";
          }
          if (chance(4)) return use(p, `${p}1`), `${p}: ${p}1`;
          return use(p, p), p !== "choose" && chance(3) ? `${p} = ${start()}` : p;
        });
        if (chance(3)) { parts.push("...rest"); env.rest = "rest"; }
        const pattern = `{ ${parts.join(", ")} }`;
        head = style === "pattern" ? `(${pattern})` : "(props)";
        if (style === "inner") lines.push(`const ${pattern} = props;`);
      }
      // What is not given is not there.
      env.objects = env.objects.map((o) => `(${o} ?? rows[0])`);
    }
    const local = () => {
      if (chance(2)) { const s = string(env, 1); lines.push(`const local = ${s};`); env.strings.push("local"); }
      if (chance(3)) { const o = object(env); lines.push(`const row = ${o};`); env.objects.push("row"); }
      if (chance(2)) {
        const s = string(env, 1);
        lines.push(solid ? `const [state, setState] = createSignal(${s});` : `const [state, setState] = useState(${r.pick([s, `() => ${s}`])});`);
        env.strings.push(solid ? "state()" : "state");
        env.set = "setState";
        env.setter = true;
      }
      if (chance(4)) {
        const s = string(env, 1);
        lines.push(solid ? `const kept = createMemo(() => ${s});` : `const kept = useMemo(() => ${s}, [${env.set ? "state, setState" : ""}]);`);
        env.strings.push(solid ? "kept()" : "kept");
      }
    };
    local();
    if (c.root && chance(3)) lines.unshift(mutation());
    const all = c.root ? made.map((m) => use1(m, env)).join("") : "";
    const tree = `<div>${node(env, made, 2)}${node(env, made, 2)}${all}</div>`;
    const body = `{\n  ${lines.join("\n  ")}\n  return ${tree};\n}`;
    const alone = !c.root && chance(2);
    const used = `import { ${solid ? "createSignal, createMemo, splitProps, mergeProps, For" : "useState, useMemo, memo, forwardRef"} } from "${solid ? "solid-js" : "react"}";`;
    const how = c.root ? "named" : r.pick(["named", "default", "wrapped", "both"]);
    c.how = how;
    const declare = {
      named: `export function ${c.name}${head} ${body}`,
      default: `export default function ${c.name}${head} ${body}`,
      wrapped: solid ? `const ${c.name} = ${head} => ${body};\nexport { ${c.name} };` : `export const ${c.name} = ${r.pick(["memo", "forwardRef"])}(${head} => ${body});`,
      both: `const ${c.name} = ${head} => ${body};\nexport default ${c.name};`,
    }[how];
    const from = made.map((m) => {
      const isDefault = m.how === "default" || m.how === "both";
      const path = m.barrel ? "./all" : `./${m.name}`;
      if (m.barrel) return `import { ${m.name} } from "${path}";`;
      if (isDefault) return chance(3) ? `import { default as ${m.name} } from "${path}";` : `import ${m.name} from "${path}";`;
      return `import { ${m.name} } from "${path}${chance(2) ? ".jsx" : ""}";`;
    });
    files[`src/${c.name}.jsx`] = `${used}\n${imports("./data")}\n${from.join("\n")}\n${declare}\n`;
    if (alone) {
      c.barrel = true;
      const isDefault = how === "default" || how === "both";
      files["src/all.js"] = `${files["src/all.js"] ?? ""}export { ${isDefault ? `default as ${c.name}` : c.name} } from "./${c.name}";\n`;
    }
    if (c.root) {
      files["src/main.jsx"] = solid
        ? `import { render } from "solid-js/web";\nimport { App } from "./App";\nrender(() => <App />, place());\n`
        : `import { createRoot } from "react-dom/client";\nimport { flushSync } from "react-dom";\nimport { App } from "./App";\nconst root = createRoot(place());\nflushSync(() => root.render(<App />));\n`;
    }
  };
  return { component };
};

// ---------------------------------------------------------------------------
// Vue and Svelte
// ---------------------------------------------------------------------------

/** For the inside of a double quoted attribute. */
const single = (code) => code.replaceAll('"', "'");

const vue = {
  component(c, made, files) {
    const env = { strings: [], objects: [], set: null };
    const inside = { strings: [], objects: [] };
    const lines = [`import { ref, computed, toRefs } from "vue";`, imports("./data")];
    made.forEach((m) => lines.push(`import ${m.name} from "./${m.name}.vue";`));
    if (c.props.length) {
      const list = c.props.map((p) => `"${p}"`).join(", ");
      const object = c.props.map((p) => (p === "item" ? `item: Object` : `${p}: ${r.pick(["String", `{ type: String, default: ${start()} }`])}`)).join(", ");
      const call = r.pick([`defineProps([${list}])`, `defineProps({ ${object} })`]);
      const style = r.pick(["bare", "props", "refs", "pattern"]);
      lines.push(style === "bare" ? `${call};` : style === "pattern" ? `const { ${c.props.join(", ")} } = ${call};` : `const props = ${call};`);
      if (style === "refs") lines.push(`const { ${c.props.map((p) => `${p}: ${p}1`).join(", ")} } = toRefs(props);`);
      for (const p of c.props) {
        const kind = p === "item" ? "objects" : "strings";
        env[kind].push(style === "refs" ? `${p}1` : p);
        const code = { bare: null, props: `props.${p}`, refs: `${p}1.value`, pattern: p }[style];
        if (code) inside[kind].push(code);
      }
      for (const e of [env, inside]) e.objects = e.objects.map((o) => `(${o} ?? rows[0])`);
    }
    if (chance(2)) { lines.push(`const local = ${string(inside, 1)};`); env.strings.push("local"); inside.strings.push("local"); }
    if (chance(3)) { lines.push(`const row = ${object(inside)};`); env.objects.push("row"); inside.objects.push("row"); }
    if (chance(2)) {
      lines.push(`const state = ref(${string(inside, 1)});`);
      env.strings.push("state"); inside.strings.push("state.value"); env.set = "state";
      if (chance(3)) lines.push(`function change1() { state.value = ${string(inside, 1)}; }`);
    }
    if (chance(3)) { lines.push(`const kept = computed(() => ${string(inside, 1)});`); env.strings.push("kept"); }
    if (c.root && chance(3)) lines.push(mutation());
    const node = (env, depth, only) => {
      const s = (d) => single(string(env, d));
      const inner = (more) => node({ ...env, strings: [...env.strings, ...(more.strings ?? [])], objects: [...env.objects, ...(more.objects ?? [])] }, depth - 1);
      const flat = [
        () => `<b :class="classes('btn', { tone: ${s()} })">a</b>`,
        () => `<b class="btn" :class="${s()}">it's a tone</b>`,
        () => `<b class="btn" :class="[${s()}, { plain: on() }]">a</b>`,
        () => `<b :class="['btn', on() && ${s()}]" :id="data()">a</b>`,
        () => `<b class="btn" v-bind="{ class: ${s(1)}, id: data() }">a</b>`,
        () => (env.set ? `<i @click="${env.set} = ${s(1)}">c</i>` : `<b class="btn">{{ ${s()} }}</b>`),
      ];
      const component = () => {
        if (!made.length) return r.pick(flat)();
        return use1(r.pick(made), env);
      };
      const use1 = (c, env) => {
        const attrs = attributes(c, env, (p, v) => (/^"\w+"$/.test(v) && r.int(2) ? `${p}=${v}` : p === v ? `:${p}` : `:${p}="${single(v)}"`), (o) => `v-bind="${single(o)}"`);
        // Classes that a component is given end up on its first element.
        const extra = chance(5) ? ` :class="${s(1)}"` : "";
        return `<${c.name} ${attrs}${extra} />`;
      };
      if (only) return use1(only, env);
      if (!depth) return r.pick([...flat, component])();
      return r.pick([
        ...flat, component, component, component, component,
        () => `<div v-for="r in ${single(list(env))}">${inner({ objects: ["r"] })}</div>`,
        () => `<div v-for="({ tone, label }, i) of ${single(list(env))}" :key="i">${inner({ strings: ["tone"] })}</div>`,
        () => `<div v-for="(v, k) in T" :key="k">${inner({ strings: ["v"] })}</div>`,
        () => `<div v-for="(v, k) in nested" :key="k">${inner({ objects: ["v"] })}</div>`,
        () => `<div v-if="on()">${inner({})}</div>`,
        () => `<div>${inner({})}${inner({})}</div>`,
      ])();
    };
    const all = c.root ? made.map((m) => node(env, 0, m)).join("") : "";
    const tree = r.int(2) || all ? `<div>${node(env, 2)}${node(env, 2)}${all}</div>` : node(env, 1);
    // Everything that is global has to be named.
    lines.push("const { data, on, key, classes } = globalThis;");
    files[`src/${c.name}.vue`] = `<script setup>\n${lines.join("\n")}\n</script>\n\n<template>\n  ${tree}\n</template>\n`;
    if (c.root) files["src/main.js"] = `import { createApp } from "vue";\nimport App from "./App.vue";\ncreateApp(App).mount(place());\n`;
  },
};

const svelte = {
  component(c, made, files) {
    const env = { strings: [], objects: [], set: null };
    const lines = [imports("./data")];
    made.forEach((m) => lines.push(`import ${m.name} from "./${m.name}.svelte";`));
    const old = c.props.length > 0 && chance(3);
    if (c.props.length) {
      if (old) {
        c.props = c.props.filter((p) => p !== "choose");
        for (const p of c.props) lines.push(`export let ${p}${p === "item" ? " = nested.x" : chance(2) ? ` = ${start()}` : " = undefined"};`);
        c.props.forEach((p) => env[p === "item" ? "objects" : "strings"].push(p));
      } else if (r.int(3)) {
        const parts = c.props.map((p) => {
          if (p !== "item" && p !== "choose" && chance(4)) return env.strings.push(`${p}1`), `${p}: ${p}1`;
          if (p === "choose") return (env.choose = p);
          env[p === "item" ? "objects" : "strings"].push(p);
          return p !== "item" && chance(3) ? `${p} = ${start()}` : p;
        });
        lines.push(`let { ${parts.join(", ")}${chance(3) ? ", ...rest" : ""} } = $props();`);
      } else {
        lines.push("const props = $props();");
        c.props.forEach((p) => p === "choose" ? (env.choose = "props.choose") : env[p === "item" ? "objects" : "strings"].push(`props.${p}`));
      }
      env.objects = env.objects.map((o) => `(${o} ?? rows[0])`);
    }
    if (chance(2)) { const s = string(env, 1); lines.push(old ? `$: local = ${s};` : `const local = $derived(${s});`); env.strings.push("local"); }
    if (chance(2)) {
      const s = string(env, 1);
      lines.push(old ? `let state = ${s};` : `let state = $state(${s});`);
      env.strings.push("state"); env.set = "state";
    }
    if (!old && chance(4)) { lines.push(`const kept = $derived.by(() => { return ${string(env, 1)}; });`); env.strings.push("kept"); }
    if (c.root && chance(3)) lines.push(mutation());
    const node = (env, depth, only) => {
      const s = (d) => string(env, d);
      const inner = (more) => node({ ...env, strings: [...env.strings, ...(more.strings ?? [])], objects: [...env.objects, ...(more.objects ?? [])] }, depth - 1);
      const flat = [
        () => `<b class={classes("btn", { tone: ${s()} })}>a</b>`,
        () => `<b class="btn {${single(s())}}">it's a tone</b>`,
        () => `<b class={["btn", ${s()}, { plain: on() }]}>a</b>`,
        () => `<b class={\`btn \${${s()}}\`} id={data()}>a</b>`,
        () => `<b class="btn" class:${r.pick(values)}={on()}>a</b>`,
        () => (env.choose ? `<i onclick={() => ${env.choose}?.(${s(1)})}>c</i>` : flat[0]()),
        () => (env.set ? `<i ${old ? "on:click" : "onclick"}={() => (${env.set} = ${s(1)})}>c</i>` : `<b class="btn">{${s()}}</b>`),
      ];
      const component = () => {
        if (!made.length) return r.pick(flat)();
        return use1(r.pick(made), env);
      };
      const use1 = (c, env) => {
        const attrs = attributes(c, env, (p, v) => (/^"\w+"$/.test(v) && r.int(2) ? `${p}=${v}` : p === v ? `{${p}}` : r.int(5) ? `${p}={${v}}` : p === "item" ? `${p}={${v}}` : `${p}="{${single(v)}}"`), (o) => `{...${o}}`);
        return `<${c.name} ${attrs} />`;
      };
      if (only) return use1(only, env);
      if (!depth) return r.pick([...flat, component])();
      return r.pick([
        ...flat, component, component, component, component,
        () => `{#each ${list(env)} as r}${inner({ objects: ["r"] })}{/each}`,
        () => `{#each ${list(env)} as { tone, label }, i (i)}${inner({ strings: ["tone"] })}{/each}`,
        () => `{#each Object.entries(T) as [k, v]}${inner({ strings: ["v"] })}{:else}none{/each}`,
        () => `{#if on()}{@const found${depth} = ${s()}}${inner({ strings: [`found${depth}`] })}{:else}${inner({})}{/if}`,
        () => `<div>${inner({})}${inner({})}</div>`,
      ])();
    };
    files[`src/${c.name}.svelte`] = `<script>\n${lines.join("\n")}\n</script>\n\n${node(env, 2)}${node(env, 2)}${c.root ? made.map((m) => node(env, 0, m)).join("") : ""}\n`;
    if (c.root) files["src/main.js"] = `import { mount, flushSync } from "svelte";\nimport App from "./App.svelte";\nmount(App, { target: place() });\nflushSync();\n`;
  },
};

const astro = {
  component(c, made, files) {
    const env = { strings: [], objects: [] };
    const lines = [imports("./data")];
    made.forEach((m) => lines.push(`import ${m.name} from "./${m.name}.astro";`));
    const use = (p, code) => env[p === "item" ? "objects" : "strings"].push(code);
    if (c.props.length) {
      const style = r.int(3);
      if (style === 0) {
        lines.push("const props = Astro.props;");
        c.props.forEach((p) => use(p, `props.${p}`));
      } else if (style === 1) {
        c.props.forEach((p) => use(p, `Astro.props.${p}`));
      } else {
        const parts = c.props.map((p) => {
          if (p !== "item" && chance(4)) return use(p, `${p}1`), `${p}: ${p}1`;
          return use(p, p), p !== "item" && chance(3) ? `${p} = ${start()}` : p;
        });
        if (chance(3)) { parts.push("...rest"); env.rest = "rest"; }
        lines.push(`const { ${parts.join(", ")} } = Astro.props;`);
      }
      env.objects = env.objects.map((o) => `(${o} ?? rows[0])`);
    }
    if (chance(2)) { const s = string(env, 1); lines.push(`const local = ${s};`); env.strings.push("local"); }
    if (chance(3)) { const o = object(env); lines.push(`const row = ${o};`); env.objects.push("row"); }
    if (c.root && chance(3)) lines.push(mutation());
    const node = (env, depth, only) => {
      const s = (d) => string(env, d);
      const inner = (more) => {
        const n = node({ ...env, strings: [...env.strings, ...(more.strings ?? [])], objects: [...env.objects, ...(more.objects ?? [])] }, depth - 1);
        return n.startsWith("{") ? `<i>${n}</i>` : n;
      };
      const use1 = (c) => {
        const attrs = attributes(c, env, (p, v) => (/^"\w+"$/.test(v) && r.int(2) ? `${p}=${v}` : p === v ? `{${p}}` : `${p}={${v}}`), (o) => `{...${o}}`);
        return `<${c.name} ${attrs} />`;
      };
      const flat = [
        () => `<b class={classes("btn", { tone: ${s()} })}>a</b>`,
        () => `<b class:list={["btn", ${s()}, { plain: on() }]}>a</b>`,
        () => `<b class={\`btn \${${s()}}\`} id={data()}>it's a tone</b>`,
        () => (env.rest ? `<b class="btn" {...${env.rest}}>a</b>` : flat[0]()),
      ];
      const component = () => (made.length ? use1(r.pick(made)) : r.pick(flat)());
      if (only) return use1(only);
      if (!depth) return r.pick([...flat, component])();
      return r.pick([
        ...flat, component, component, component, component,
        () => `{${list(env)}.map((r) => ${inner({ objects: ["r"] })})}`,
        () => `{${list(env)}.map(({ tone, label }, i) => (${inner({ strings: ["tone"] })}))}`,
        () => `{Object.entries(T).map(([k, v]) => ${inner({ strings: ["v"] })})}`,
        () => `<div>{on() ? ${inner({})} : ${inner({})}}</div>`,
        () => `<div>${inner({})}${inner({})}</div>`,
      ])();
    };
    const wrap = (n) => `<div>${n}</div>`;
    files[`src/${c.name}.astro`] = `---\n${lines.join("\n")}\n---\n${wrap(node(env, 2))}${wrap(node(env, 2))}${c.root ? made.map((m) => node(env, 0, m)).join("") : ""}\n`;
  },
};

// ---------------------------------------------------------------------------
// Building and running
// ---------------------------------------------------------------------------

const made = [];
after(() => made.forEach((dir) => rmSync(dir, { recursive: true, force: true })));

/** The answers of `prune`, and the projects built into a directory. */
const build = async (name, framework, example, plugins) => {
  const drawn = Array.from({ length: COUNT }, () => project(framework, framework === vue ? names : more));
  const projects = drawn.map((p) => p.files);
  const answers = oracle(projects.map((scripts) => ({ ubis: css, scripts })));
  const home = join(root, "examples", example);
  // Inside, so that packages are found.
  const dir = join(home, "node_modules", `.ubis-${name}-${process.pid}`);
  made.push(dir);
  const input = {};
  projects.forEach((files, i) => {
    for (const [path, body] of Object.entries(files)) {
      const file = join(dir, "in", String(i), path);
      mkdirSync(dirname(file), { recursive: true });
      writeFileSync(file, body);
      if (/main\.jsx?$/.test(path)) input[`p${i}`] = file;
    }
  });
  const load = (pkg) => import(pathToFileURL(join(home, "node_modules", pkg)).href);
  const vite = await load("vite/dist/node/index.js");
  await vite.build({
    root: dir, configFile: false, logLevel: "silent", base: "./",
    plugins: await plugins(load),
    build: { outDir: join(dir, "out"), minify: false, target: "esnext", modulePreload: false, rollupOptions: { input, preserveEntrySignatures: false, output: { entryFileNames: "[name].js" } } },
  });
  writeFileSync(join(dir, "out", "index.html"), "<!DOCTYPE html><body></body>");
  return { projects, tame: drawn.map((p) => !p.wild), answers, dir: join(dir, "out") };
};

/** Runs in the page: what the elements and the helper get. */
const run = async ({ count, left, outside, seed }) => {
  let s = seed;
  const int = (n) => { s = (Math.imul(s, 1103515245) + 12345) & 0x7fffffff; return (s >> 8) % n; };
  let place, seen;
  Object.assign(globalThis, {
    data: () => outside[int(outside.length)],
    on: () => int(2) === 0,
    key: () => (int(2) ? "x" : "y"),
    place: () => place,
    change: (o) => { for (const v of [o, ...Object.values(o)]) if (Object(v) === v) { v.tone = globalThis.data(); v.x = globalThis.data(); } },
    classes: (_, { tone }) => { if (Object(tone) !== tone) seen.add(String(tone)); return `btn ${tone}`; },
  });
  const wrong = [], failed = [];
  let uses = 0;
  for (let i = 0; i < count; i++) {
    seen = new Set();
    // What happens depends on chance, so each of them starts anew a few times.
    for (let start = 0; start < 4; start++) {
      place = document.createElement("div");
      document.body.append(place);
      const look = () => { for (const b of place.querySelectorAll(".btn")) for (const c of b.classList) seen.add(c); };
      try {
        await import(`./p${i}.js?${start}`);
        look();
        for (let round = 0; round < 6; round++) {
          const all = place.querySelectorAll("i");
          if (!all.length) break;
          all[int(all.length)].click();
          await new Promise((ok) => queueMicrotask(ok));
          await Promise.resolve();
          look();
        }
      } catch (e) { failed.push(`${i}: ${e.message}`); }
      place.remove();
    }
    uses += seen.size;
    for (const v of seen) if (left[i].includes(v)) wrong.push([i, v]);
  }
  return { wrong, failed, uses };
};

const frameworks = {
  react: [jsx(false), "react-vite", async (load) => [(await load("@vitejs/plugin-react/dist/index.js")).default()]],
  solid: [jsx(true), "vite-frameworks", async (load) => [(await load("vite-plugin-solid/dist/esm/index.mjs")).default()]],
  vue: [vue, "vite-frameworks", async (load) => [(await load("@vitejs/plugin-vue/dist/index.mjs")).default()]],
  svelte: [svelte, "vite-frameworks", async (load) => [(await load("@sveltejs/vite-plugin-svelte/src/index.js")).svelte({ configFile: false, onwarn: () => {} })]],
};
/** Projects without data from outside of which nothing is left out. */
const report = (name, { projects, tame, answers }, uses, failed) => {
  const show = (i) => Object.entries(projects[i]).map(([p, t]) => `--- ${p}\n${t}`).join("\n");
  const some = answers.map((a) => a.recipes > 0 || a.values.some((v) => outside.includes(v)));
  const kept = tame.flatMap((t, i) => (t && !some[i] ? [i] : []));
  const all = tame.filter(Boolean).length;
  console.log(`# ${name}: ${some.filter(Boolean).length} of ${COUNT} projects with something left out, ${kept.length} of ${all} without data from outside kept, ${uses} uses, ${failed.length} did not run`);
  if (process.env.SHOW) console.log(failed.slice(0, 5).join("\n"), failed.length ? show(parseInt(failed[0])) : "");
  if (process.env.KEPT) kept.sort((a, b) => show(a).length - show(b).length).slice(0, +process.env.KEPT).forEach((i) => console.log(`##### ${name} ${i} ${JSON.stringify(answers[i])}\n${show(i)}`));
  assert(kept.length < all / 20 && failed.length < COUNT / 10 && uses > COUNT, failed[0]);
};
const none = ({ projects }, wrong) => {
  if (!wrong.length) return;
  const [i, value] = wrong[0];
  const files = Object.entries(projects[i]).map(([p, t]) => `--- ${p}\n${t}`);
  assert.fail(`${value} is used, but left out (${wrong.length} cases)\n${files.join("\n")}`);
};

for (const [name, [framework, example, plugins]] of Object.entries(frameworks)) {
  test(`${name}: no value that a component gets is left out (seed ${seed})`, async () => {
    const built = await build(name, framework, example, plugins);
    const { base, close } = await serve(built.dir);
    const browser = await engines.chromium.launch();
    try {
      const { page } = await open(browser, `${base}/`);
      const left = built.answers.map((a) => a.values);
      const { wrong, failed, uses } = await page.evaluate(run, { count: COUNT, left, outside, seed: seed & 0xffff });
      none(built, wrong);
      report(name, built, uses, failed);
    } finally {
      await browser.close();
      close();
    }
  });
}

test(`astro: no value that a component gets is left out (seed ${seed})`, async () => {
  const drawn = Array.from({ length: COUNT }, () => project(astro, names));
  const projects = drawn.map((p) => p.files);
  const home = join(root, "examples/astro");
  const dir = join(home, "node_modules", `.ubis-astro-${process.pid}`);
  made.push(dir);
  const write = (path, body) => {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), body);
  };
  projects.forEach((files, i) => {
    for (const [path, body] of Object.entries(files)) write(`src/p${i}/${path}`, body);
    files["src/pages/index.astro"] = `---\nimport App from "../App.astro";\n---\n<App /><App /><App /><App />\n`;
    write(`src/pages/p${i}.astro`, files["src/pages/index.astro"].replace("../", `../p${i}/src/`));
  });
  write("package.json", `{ "type": "module" }`);
  const answers = oracle(projects.map((scripts) => ({ ubis: css, scripts })));
  // On its own, because it takes some places from where it is started.
  write("build.mjs", `import { build } from "astro";
let s = ${seed};
const int = (n) => ((s = (Math.imul(s, 1103515245) + 12345) & 0x7fffffff), (s >> 8) % n);
const outside = ${JSON.stringify(outside)};
Object.assign(globalThis, {
  data: () => outside[int(outside.length)],
  on: () => int(2) === 0,
  key: () => (int(2) ? "x" : "y"),
  change: (o) => { for (const v of [o, ...Object.values(o)]) if (Object(v) === v) { v.tone = data(); v.x = data(); } },
  classes: (_, { tone }) => "btn " + tone,
});
await build({ root: import.meta.dirname, configFile: false, logLevel: "error", build: { format: "file" } });
`);
  await sh("node build.mjs", { cwd: dir, maxBuffer: 1 << 26, env: { ...process.env, ASTRO_TELEMETRY_DISABLED: "1" } });
  const wrong = [];
  let uses = 0;
  answers.forEach((a, i) => {
    const html = readFileSync(join(dir, `dist/p${i}.html`), "utf8");
    const seen = new Set([...html.matchAll(/ class="([^"]*)"/g)].flatMap((m) => m[1].split(" ")));
    uses += seen.size;
    for (const v of seen) if (a.values.includes(v)) wrong.push([i, v]);
  });
  const built = { projects, tame: drawn.map((p) => !p.wild), answers };
  none(built, wrong);
  report("astro", built, uses, []);
});
