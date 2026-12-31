//! What is followed, and what must not be.

use crate::{Options, Prune, compile};
use ubis_analysis::Source;

const RECIPES: &str = "@recipe btn { @axis tone(plain, danger, ghost) default(plain); \
    @variant tone(danger) {} @variant tone(ghost) {} }";

/// Is `ghost`, which is written nowhere, left out?
fn read(files: &[(&str, &str)]) -> bool {
    let source = |path: &str, text: &str| Source {
        path: path.into(),
        text: text.into(),
    };
    let options = Options {
        prune: Some(Prune {
            files: files.iter().map(|f| source(f.0, f.1)).collect(),
            keep: Vec::new(),
        }),
        ..Options::default()
    };
    let pruned = compile(&[source("r.ubis.css", RECIPES)], &options).pruned;
    let pruned = pruned.unwrap();
    assert!(pruned.recipes.is_empty(), "{files:?}");
    let left: Vec<&str> = pruned.values.iter().map(|v| v.2.as_str()).collect();
    left.contains(&"ghost")
}

const USE: &str = "classes('btn', { tone })";

fn all(path: &str, want: bool, texts: &[&str]) {
    for text in texts {
        let text = text.replace("USE", USE);
        assert_eq!(read(&[(path, &text)]), want, "{text}");
    }
}

#[test]
fn properties_of_components() {
    all(
        "a.tsx",
        true,
        &[
            "function B({ tone }) { return <b className={USE} /> } <B tone='danger' />",
            "const B = ({ tone }) => <b className={USE} />; <B tone={on ? 'danger' : 'plain'} />",
            "const B = ({ tone = 'plain', onClick }) => <b className={USE} />; <B onClick={x} />; <B tone=\"danger\">{x}</B>",
            "const B = ({ kind: tone }) => <b className={USE} />; <B kind='danger' tone={x} />",
            "const B = ({ tone }: { tone?: Tone; b: C }) => <b className={USE} />; <B tone='danger' b={x} />",
            "function B(props: Props) { return <b className={classes('btn', { tone: props.tone })} /> } <B tone='danger' other={x} />",
            "const B: FC<Props> = (props) => { const { tone } = props; return <b className={USE} /> }; <B tone='danger' />",
            "const B: FC<Props> = (props) => { const { a, ...rest } = props; return <b className={classes('btn', { tone: rest.tone })} /> }; <B tone='danger' a={x} />",
            // Passed on to another one.
            "const A = ({ tone }) => <b className={USE} />; const B = ({ tone, x }) => <A tone={tone} />; <B tone='danger' x={x} />",
            "const A = ({ tone }) => <b className={USE} />; const B = (props) => <A {...props} />; <B tone='danger' />",
            "const A = ({ tone }) => <b className={USE} />; <A {...{ tone: 'danger' }} />",
            "const A = ({ tone }) => tone ? <A tone='danger' /> : <b className={USE} />; <A tone='plain' />",
            // Wrapped.
            "import { memo } from 'react'; const A = memo(({ tone }) => <b className={USE} />); <A tone='danger' />",
            "import { forwardRef } from 'react'; const A = forwardRef<HTMLElement, Props>(({ tone }, ref) => <b ref={ref} className={USE} />); A.displayName = 'A'; <A tone='danger' />",
            "import { forwardRef } from 'react'; const A = forwardRef(function A({ tone }, ref) { return <b className={USE} /> })",
            "import { memo } from 'react'; const A = ({ tone }) => <b className={USE} />; const M = memo(A); <M tone='danger' />",
            "import { createElement } from 'react'; const A = ({ tone }) => <b className={USE} />; createElement(A, { tone: 'danger' }, x)",
            // Classes in a property.
            "const A = ({ className }) => <b className={`btn ${className}`} />; <A className='danger' />",
            "const A = ({ className, ...rest }) => <b className={`btn ${className}`} {...rest} />; <A className='danger' id={x} />",
            "type T = ComponentProps<typeof A>; const A = ({ tone }) => <b className={USE} />; <A tone='danger' />",
            // It comes with it.
            "import { splitProps } from 'solid-js'; const A = (p) => { const [own, rest] = splitProps(p, ['tone']); return <b class={classes('btn', { tone: own.tone })} /> }; <A tone='danger' x={x} />",
            "import { mergeProps } from 'solid-js'; const A = (p) => { const q = mergeProps({ tone: 'plain' }, p); return <b class={classes('btn', { tone: q.tone })} /> }; <A tone='danger' x={x} />",
        ],
    );
    all(
        "a.tsx",
        false,
        &[
            "const B = ({ tone }) => <b className={USE} />; <B tone={x} />",
            "const B = ({ tone }) => <b className={USE} />; <B {...x} />",
            "const B = ({ tone }) => <b className={USE} />; <B tone='danger' />; f(B)",
            "const B = ({ tone }) => <b className={USE} />; <B tone='danger' />; <C as={B} tone={x} />",
            "const B = ({ tone }) => <b className={USE} />; <B tone='danger' />; const C = B; <C tone={x} />",
            "const B = ({ tone }) => <b className={USE} />; <B tone='danger' />; const o = { B }; <o.B tone={x} />",
            "const B = ({ tone }) => <b className={USE} />; B.defaultProps = { tone: x }; <B />",
            "const B = ({ tone = x }) => <b className={USE} />; <B />",
            "const B = ({ tone }) => <b className={USE} />; <B tone='a&#103;host' />",
            "const B = (props) => { props.tone = x; return <b className={classes('btn', { tone: props.tone })} /> }; <B tone='danger' />",
            "const B = (props) => { f(props); return <b className={classes('btn', { tone: props.tone })} /> }; <B tone='danger' />",
            "const B = ({ children: tone }) => <b className={USE} />; <B>{x}</B>",
            "import { cloneElement } from 'react'; const B = ({ tone }) => <b className={USE} />; cloneElement(<B tone='danger' />, { tone: x })",
            "import { createElement } from 'react'; const A = ({ tone }) => <b className={USE} />; createElement(A, x)",
            "const forwardRef = x; const A = forwardRef(({ tone }) => <b className={USE} />); <A tone='danger' />",
            "const A = ({ className }) => <b className={`btn ${className}`} />; <A className={x} />",
            "const A = ({ className, ...rest }) => <b className={`btn ${className}`} {...rest} />; <A className='danger' {...x} />",
            "const A = ({ a, ...rest }) => <b className='btn' {...rest} />; <A className={x} />",
            // A framework can call it.
            "export default function B({ tone }) { return <b className={USE} /> }",
            "export function B({ tone }) { return <b className={USE} /> } <B tone='danger' />",
            "customElements.define('x', class { b({ tone }) { return USE } })",
        ],
    );
}

#[test]
fn components_in_other_files() {
    let b = |head: &str| {
        format!("{head} B({{ tone }}) {{ return <b className={{classes('btn', {{ tone }})}} /> }}")
    };
    let (named, default) = (b("export function"), b("export default function"));
    let arrow = "const B = ({ tone }) => <b className={classes('btn', { tone })} />; export { B as Button }; export default B";
    let files = |button: (&str, &str), rest: &[(&str, &str)]| {
        let mut all = vec![button];
        all.extend(rest);
        read(&all)
    };
    for (there, use_) in [
        (&named, "import { B } from './b'; <B tone='danger' />"),
        (
            &named,
            "import { B as C } from './b.js'; <C tone='danger' />",
        ),
        (
            &named,
            "import X, { type Y, B } from './b'; <B tone='danger' />",
        ),
        (&named, "import * as ui from './b'; <ui.B tone='danger' />"),
        (&named, "import { B } from '@/src/b'; <B tone='danger' />"),
        (
            &default,
            "import Button from './b'; <Button tone='danger' />",
        ),
        (
            &default,
            "import { default as C } from './b'; <C tone='danger'></C>",
        ),
        (
            &default,
            "import { lazy } from 'react'; const C = lazy(() => import('./b')); <C tone='danger' />",
        ),
        (
            &arrow.to_string(),
            "import { Button } from './b'; <Button tone='danger' />",
        ),
        (
            &arrow.to_string(),
            "import C from './b'; <C tone='danger' />",
        ),
    ] {
        assert!(
            files(("src/b.tsx", there), &[("src/a.tsx", use_)]),
            "{use_}"
        );
        // Another one does it differently.
        let other = use_.replace("tone='danger'", "tone={x}");
        let rest = [("src/a.tsx", use_), ("src/c.tsx", other.as_str())];
        assert!(!files(("src/b.tsx", there), &rest), "{other}");
    }
    let button = ("src/ui/b.tsx", default.as_str());
    let barrel = (
        "src/ui/index.ts",
        "export { default as Button } from './b'; export * from './c'",
    );
    let use_ = "import { Button } from './ui'; <Button tone='danger' />";
    assert!(files(button, &[barrel, ("src/a.tsx", use_)]));
    assert!(files(
        button,
        &[barrel, ("src/a.tsx", &use_.replace("./ui", "~/src/ui"))]
    ));
    for other in [
        "import { Button } from './ui'; <Button tone={x} />",
        "import { Button } from '#ui'; <Button tone={x} />",
        "import { Button } from '@acme/things'; <Button tone={x} />",
        "import * as ui from './ui'; f(ui)",
        "import * as ui from './ui'; <ui.Button tone={x} />",
        "import B from '@acme/b'; <B tone={x} />",
        "import('./ui/b').then(f)",
        "const B = await import(`./ui/${name}.tsx`)",
        "import.meta.glob('./ui/*.tsx')",
        "import.meta.glob(['./ui/*.tsx'])",
        "import(name)",
        "const b = require('./ui/b')",
        "export { Button } from './ui'",
        "import { Button } from './ui'; export default { component: Button, args: { tone: x } }",
    ] {
        let rest = [barrel, ("src/a.tsx", use_), ("src/c.tsx", other)];
        // Only passed on, and used by nobody there.
        let fine = other.starts_with("export { Button }");
        assert_eq!(files(button, &rest), fine, "{other}");
    }
    // Loaded by where it is.
    let page = ("src/pages/b.tsx", default.as_str());
    let use_ = "import B from './pages/b'; <B tone='danger' />";
    assert!(!files(page, &[("src/a.tsx", use_)]));
    let mdx = ("src/a.mdx", "import { B } from './b'\n<B tone={x} />");
    let use_ = ("src/a.tsx", "import { B } from './b'; <B tone='danger' />");
    assert!(!files(("src/b.tsx", &named), &[use_, mdx]));
    // Scripts on one page share their names.
    let b = "function b(tone) { return classes('btn', { tone }) }";
    assert!(files(("b.js", b), &[("a.js", "b('danger')")]));
    assert!(!files(("b.js", b), &[("a.js", "b(x)")]));
    assert!(!files(("b.js", b), &[("a.html", "<a onclick='b(x)'>")]));
    assert!(files(
        ("b.js", b),
        &[("a.html", "<a onclick=\"b('danger')\">")]
    ));
}

#[test]
fn elements_of_lists() {
    all(
        "a.tsx",
        true,
        &[
            "['danger', 'plain'].map((tone) => USE)",
            "const T = ['danger', 'plain']; T.map(tone => USE)",
            "const T = ['danger'] as const; for (const tone of T) USE",
            "const T = [{ tone: 'danger', label: x }]; T.map(({ tone }) => USE)",
            "const T = [{ tone: 'danger', label: x }]; T.filter(u => u.label).map((t, i) => classes('btn', { tone: t.tone }))",
            "const T = [{ tone: 'danger', label: x }]; for (const { tone } of T) USE",
            "const T = { a: 'danger' }; Object.values(T).forEach((tone) => USE)",
            "const T = { danger: x, plain: x }; Object.keys(T).map((tone) => USE)",
            "const T = { danger: x, plain: x }; Object.entries(T).map(([tone, label]) => USE)",
            "const T = { danger: x, plain: x }; for (const tone in T) USE",
            "const T = [['danger', x]]; T.map(([tone]) => USE)",
            "const T = [{ tone: 'danger' }]; const f = (t) => classes('btn', { tone: t.tone }); T.map(f)",
            "const T = [{ id: 1, tone: 'danger' }]; const { tone } = T.find((t) => t.id === x) ?? T[0]; USE",
            "const T = ['danger']; T.map((tone) => <B tone={tone} />); const B = ({ tone }) => <b className={USE} />",
            "const T = ['danger']; <b>{T.map((tone) => <i className={USE} />)}</b>",
            "import { For } from 'solid-js'; const T = ['danger']; <For each={T}>{(tone) => <i class={USE} />}</For>",
            "const T = ['danger']; const U = T.map((a) => ({ tone: a, x })); U.map(({ tone }) => USE)",
        ],
    );
    all(
        "a.tsx",
        false,
        &[
            "x.map((tone) => USE)",
            "['danger', x].map((tone) => USE)",
            "const T = ['danger']; T.push(x); T.map(tone => USE)",
            "const T = ['danger']; T.map((tone, i, all) => { all[1] = x; return USE })",
            "const T = [{ tone: 'danger' }]; T.map((t) => { t.tone = x }); T.map((t) => classes('btn', { tone: t.tone }))",
            "const T = [{ tone: 'danger' }]; T.forEach(f); T.map((t) => classes('btn', { tone: t.tone }))",
            "const T = [{ tone: 'danger' }]; const f = (t) => { t.tone = x }; T.forEach(f); T.map((t) => classes('btn', { tone: t.tone }))",
            "const T = [{ tone: 'danger' }]; for (const t of T) t.tone = x; T.map((t) => classes('btn', { tone: t.tone }))",
            "const T = { danger: x, [x]: x }; Object.keys(T).map((tone) => USE)",
            "const T = { danger: x }; T[x] = x; Object.keys(T).map((tone) => USE)",
            "const T = { danger: x }; Object.entries(T).map(([l, tone]) => USE)",
            "['danger'].reduce((tone, y) => USE)",
            "['danger'].map(function (tone) { tone = x; return USE })",
            "o.items.map((tone) => USE)",
            "new T(['danger']).map((tone) => USE)",
            "const T = ['danger']; f(T).map((tone) => USE)",
            "const T = ['danger']; for (const [tone] of T) USE",
            "'danger'.split('').map((tone) => USE)",
            "const For = x; const T = ['danger']; <For each={T}>{(tone) => <i class={USE} />}</For>",
        ],
    );
}

#[test]
fn tables_in_tables() {
    let used = |s: &str| format!("{s}; classes('btn', {{ tone: T[x].tone }})");
    for table in [
        "const T = { a: { tone: 'danger', label: x } }",
        "const T = { a: { tone: 'danger' }, b: { label: x } } as const",
        "const A = { tone: 'danger' }; const T = { a: A, b: A }",
        "const A = { tone: 'danger' }; const T = { A }",
        "const A = { tone: 'danger' }; const T = [A, { ...A, label: x }]",
        "const T = [{ tone: 'danger' }]; const row = T[y]; f(row.tone)",
        "const T = [{ tone: 'danger' }]; if (T[y] === T[z]) f(T[y].tone, T.length)",
        "const T = { a: { tone: 'danger' } }; const { a, b: { tone } } = T; f(a.tone)",
        "const make = (tone) => ({ tone, x }); const T = [make('danger')]",
        "enum E { A = 'danger', B = 'plain' } const T = [{ tone: E.A }]",
    ] {
        assert!(read(&[("a.ts", &used(table))]), "{table}");
    }
    for table in [
        "const T = { a: { tone: x } }",
        "const T = { a: { tone: 'danger' } }; T.a.tone = x",
        "const T = { a: { tone: 'danger' } }; T.b = x",
        "const T = { a: { tone: 'danger' } }; const a = T.a; a.tone = x",
        "const T = { a: { tone: 'danger' } }; const a = y ? T.a : T.b; a.tone = x",
        "const T = { a: { tone: 'danger' } }; let a; a = T.a; a.tone = x",
        "const T = { a: { tone: 'danger' } }; const { a } = T; a.tone = x",
        "const T = { a: { tone: 'danger' } }; const { ...U } = T; U.a.tone = x",
        "const T = { a: { tone: 'danger' } }; const U = { ...T }; U.a.tone = x",
        "const T = { a: { tone: 'danger' } }; f(T.a)",
        "const T = { a: { tone: 'danger' } }; Object.assign(T.a, x)",
        "const T = { a: { tone: 'danger' } }; const f = () => T.a; f().tone = x",
        "const T = { a: { tone: 'danger' } }; const f = (r) => { r.tone = x }; f(T.a)",
        "const T = { a: { tone: 'danger' } }; const o = { r: T.a }; o.r.tone = x",
        "const T = { a: { tone: 'danger' } }; [T.a].forEach((r) => { r.tone = x })",
        "const T = { a: { tone: 'danger' } }; Object.values(T).forEach((r) => { r.tone = x })",
        "const T = { a: { tone: 'danger' } }; Object.freeze(T).a.tone = x",
        "const A = { tone: 'danger' }; const T = { a: A }; A.tone = x",
        "const T = { a: { tone: 'danger' } }; <B row={T.a} />; const B = ({ row }) => { row.tone = x }",
        "const T = { a: { tone: 'danger' } }; <B row={T.a} />",
        "const T = { a: { tone: 'danger' } }; this.t = T",
        "const T = { a: { tone: 'danger' } }; delete T.a.tone; T.a = f(T)",
        "const T = { a: 'danger' }",
        "enum E { A = 'danger', B = x } const T = [{ tone: E.B }]",
    ] {
        let fine = table == "const T = { a: 'danger' }";
        assert_eq!(read(&[("a.tsx", &used(table))]), fine, "{table}");
    }
    let there = "export const T = { a: { tone: 'danger' } }";
    let here = used("import { T } from './t'");
    let other = |s: &str| read(&[("a.ts", &here), ("t.ts", there), ("c.ts", s)]);
    assert!(other("import { T } from './t'; f(T.a.tone)"));
    assert!(!other("import { T } from './t'; f(T.a)"));
    assert!(!other("import { T as U } from './t'; U.a.tone = x"));
    assert!(!other("import * as t from './t'; t.T.a.tone = x"));
    assert!(other("import * as t from './t'; f(t.T.a.tone)"));
}

#[test]
fn values_that_change() {
    all(
        "a.tsx",
        true,
        &[
            "import { useState } from 'react'; const [tone, setTone] = useState('plain'); USE; <b onClick={() => setTone('danger')} />",
            "import { useState } from 'react'; const [tone, setTone] = useState<'plain' | 'danger'>('plain'); USE; setTone((t) => t === 'plain' ? 'danger' : t)",
            "import { useState, useEffect } from 'react'; const [tone, setTone] = useState(() => 'plain'); USE; useEffect(() => setTone('danger'), [tone, setTone])",
            "import React from 'react'; const [tone] = React.useState('danger'); USE",
            "import { useMemo } from 'react'; const tone = useMemo(() => x ? 'danger' : 'plain', [x]); USE",
            "import { createSignal } from 'solid-js'; const [t, set] = createSignal('plain'); set('danger'); classes('btn', { tone: t() })",
            "import { createMemo } from 'solid-js'; const t = createMemo(() => x ? 'danger' : 'plain'); classes('btn', { tone: t() })",
            "import { ref } from 'vue'; const t = ref('plain'); t.value = 'danger'; classes('btn', { tone: t.value })",
            "import { ref, computed } from 'vue'; const a = ref(x); const t = computed(() => a.value ? 'danger' : 'plain'); classes('btn', { tone: t.value })",
        ],
    );
    all(
        "a.tsx",
        false,
        &[
            "import { useState } from 'react'; const [tone, setTone] = useState('plain'); USE; setTone(x)",
            "import { useState } from 'react'; const [tone, setTone] = useState('plain'); USE; <b onClick={setTone} />",
            "import { useState } from 'react'; const [tone, ...rest] = useState('plain'); USE; rest[0](x)",
            "import { useState } from 'react'; const [tone, setTone] = useState('plain'); USE; setTone((t) => t + x)",
            "import { useState } from 'react'; const [tone, setTone] = useState(x); USE",
            "const useState = x; const [tone, setTone] = useState('plain'); USE",
            "import { useState } from './mine'; const [tone, setTone] = useState('plain'); USE",
            "import { createSignal } from 'solid-js'; const [t, set] = createSignal('plain'); set(x); classes('btn', { tone: t() })",
            "import { ref } from 'vue'; const t = ref('plain'); t.value = x; classes('btn', { tone: t.value })",
            "import { ref } from 'vue'; const t = ref('plain'); f(t); classes('btn', { tone: t.value })",
            "import { ref } from 'vue'; const t = ref('plain'); t.value += x; classes('btn', { tone: t.value })",
            "import { ref } from 'vue'; const t = ref({ tone: 'plain' }); t.value.tone = x; classes('btn', { tone: t.value.tone })",
        ],
    );
}

#[test]
fn vue() {
    all(
        "a.vue",
        true,
        &[
            "<script setup>const tone = on ? 'danger' : 'plain'</script><template><b class='btn' :class='tone' /></template>",
            "<script setup>import { ref } from 'vue'; const tone = ref('plain')</script><template><b class='btn' :class='tone' @click=\"tone = 'danger'\">tone = x</b></template>",
            "<script setup>const T = { a: 'danger' }</script><template><b class='btn' :class='[T[x], { plain: y }]' /></template>",
            "<script setup>const T = [{ tone: 'danger', label: x }]</script><template><b v-for='t in T' :key='t.label' class='btn' :class='t.tone'>{{ t.label }}</b></template>",
            "<script setup>const T = ['danger']</script><template><b v-for='(t, i) of T' class='btn' :class='t'>{{ i }}</b></template>",
            "<script setup>const T = { a: 'danger' }</script><template><b v-for='(t, k) in T' :id='k' class='btn' :class='t' /></template>",
            "<script setup>const tone = 'danger'</script><template><b class='btn' v-bind='{ class: tone, id: x }' /></template>",
        ],
    );
    all(
        "a.vue",
        false,
        &[
            "<template><b class='btn' :class='tone' /></template>",
            "<script setup>const tone = x</script><template><b class='btn' :class='tone' /></template>",
            "<script setup>import { ref } from 'vue'; const tone = ref('plain')</script><template><b class='btn' :class='tone' /><input v-model='tone'></template>",
            "<script setup>import { ref } from 'vue'; const tone = ref('plain')</script><template><b class='btn' :class='tone' @click='tone = $event.x' /></template>",
            "<script setup>const tone = 'danger'</script><template><b v-for='tone in x' class='btn' :class='tone' /></template>",
            "<script setup>const tone = 'danger'</script><template><C v-slot='{ tone }'><b class='btn' :class='tone' /></C></template>",
            "<script setup>const tone = 'danger'</script><template><C #a='{ tone }'><b class='btn' :class='tone' /></C></template>",
            "<script setup>const tone = 'danger'</script><template><b class='btn' v-bind='x' /></template>",
            "<script setup>defineProps(['tone'])</script><template><b class='btn' :class='tone' /></template>",
            "<script setup>const tone = 'danger'</script><template lang='pug'>b.btn(:class='tone')</template>",
        ],
    );

    let button = |script: &str| {
        format!(
            "<script setup lang='ts'>{script}</script><template><b class='btn' :class='tone'><slot /></b></template>"
        )
    };
    let page = |tag: &str| {
        format!("<script setup>import Btn from './Btn.vue'</script><template>{tag}</template>")
    };
    let two = |script: &str, tag: &str| {
        read(&[
            ("src/Btn.vue", button(script).as_str()),
            ("src/A.vue", page(tag).as_str()),
        ])
    };
    for script in [
        "defineProps<{ tone?: 'plain' | 'danger' }>()",
        "defineProps(['tone'])",
        "defineProps({ tone: String, x: Number })",
        "defineProps({ tone: { type: String, default: 'plain' } })",
        "withDefaults(defineProps<{ tone?: Tone }>(), { tone: 'plain' })",
        "const { tone = 'plain' } = defineProps<{ tone?: Tone }>()",
        "import { toRefs } from 'vue'; const props = defineProps<P>(); const { tone } = toRefs(props)",
        "import { computed } from 'vue'; const props = defineProps<P>(); const tone = computed(() => props.tone)",
    ] {
        for tag in [
            "<Btn tone='danger' />",
            "<btn :tone=\"on ? 'danger' : 'plain'\" :x='y'>a</btn>",
        ] {
            assert!(two(script, tag), "{script} {tag}");
        }
        for tag in [
            "<Btn :tone='x' />",
            "<Btn v-bind='x' />",
            "<Btn v-bind:tone='x' />",
            "<Btn :[x]='y' />",
            "<Btn v-model:tone='x' />",
            "<Btn tone='danger' /><component :is='Btn' :tone='x' />",
        ] {
            assert!(!two(script, tag), "{script} {tag}");
        }
    }
    assert!(!two("defineProps({ tone: { default: x } })", "<Btn />"));
    // Nobody imports it, but some tools do.
    let auto = |tag: &str| {
        let page = format!("<template>{tag}</template>");
        let button = button("defineProps(['tone'])");
        read(&[("src/ui/Btn.vue", &button), ("src/A.vue", &page)])
    };
    assert!(auto("<Btn tone='danger' />"));
    assert!(auto("<UiBtn tone='danger' />"));
    assert!(!auto("<UiBtn :tone='x' /><Btn tone='danger' />"));
    assert!(!auto("<ui-btn :tone='x' /><Btn tone='danger' />"));
    assert!(!auto(
        "<Btn tone='danger' /><component is='Btn' :tone='x' />"
    ));
    // `createApp` gives none.
    let main = (
        "src/main.js",
        "import { createApp } from 'vue'; import Btn from './Btn.vue'; createApp(Btn).mount('#a')",
    );
    let b = button("defineProps(['tone'])");
    assert!(read(&[("src/Btn.vue", &b), main]));
    let router = (
        "src/r.js",
        "export const routes = [{ component: () => import('./Btn.vue') }]",
    );
    assert!(!read(&[("src/Btn.vue", &b), main, router]));
}

#[test]
fn classes_given_to_a_component() {
    let button = "<template><b class='btn'><slot /></b></template>";
    let vue = |page: &str| {
        let head = "import Btn from './Btn.vue'; import Box from './Box.vue'; \
                    import { Link } from 'links'; const a = 'danger'";
        let page = format!("<script setup>{head}</script><template>{page}</template>");
        read(&[
            ("src/Btn.vue", button),
            (
                "src/Box.vue",
                "<script setup>import Btn from './Btn.vue'</script><template><Btn /></template>",
            ),
            ("src/A.vue", &page),
        ])
    };
    for page in [
        "<Btn class='danger' />",
        "<Btn :class='a' />",
        "<Btn :class=\"on ? 'danger' : ''\" />",
        "<Btn v-bind='{ id: x }' />",
        "<Link :class='x' />",
    ] {
        assert!(vue(page), "{page}");
    }
    for page in [
        "<Btn :class='x' />",
        "<btn :class='x' />",
        "<Btn v-bind='x' />",
        "<Btn :class='{ [x]: y }' />",
        "<Box :class='x' />",
        "<component :is='Box' :class='x' />",
        "<Link as-child :class='x'><b class='btn' /></Link>",
        "<Link :class='x'><Btn /></Link>",
    ] {
        assert!(!vue(page), "{page}");
    }
    all(
        "a.tsx",
        false,
        &["<Slot className={x}><b className='btn' /></Slot>"],
    );
    all(
        "a.tsx",
        true,
        &["<Box className={x}><b className='btn' /></Box>"],
    );
}

#[test]
fn svelte() {
    all(
        "a.svelte",
        true,
        &[
            "<script>const tone = on ? 'danger' : 'plain'</script><b class='btn {tone}'>it's {x}</b>",
            "<script>let tone = $state('plain')</script><b class=\"btn {tone}\" onclick={() => (tone = 'danger')}></b>",
            "<script>let on = $state(x); let tone = $derived(on ? 'danger' : 'plain')</script><b class={['btn', tone]}></b>",
            "<script>let { x } = $props(); $: tone = x ? 'danger' : 'plain'</script><b class='btn {tone}'></b>",
            "<script>const T = [{ tone: 'danger', label: x }]</script>{#each T as { tone, label }, i (label)}<b class='btn {tone}'>{i}</b>{:else}no{/each}",
            "<script>const T = { a: 'danger' }</script>{#if x}{@const tone = T[x]}<b class='btn {tone}'></b>{/if}",
            "<b class='btn' class:danger={x}></b>",
            "<script>const a = x</script><b class='btn danger' {a}></b>",
        ],
    );
    all(
        "a.svelte",
        false,
        &[
            "<b class='btn {tone}'></b>",
            "<script>const tone = 'danger'</script><b class='btn {tone}{x}'></b>",
            "<script>const tone = 'danger'</script><b class='btn x-{tone}'></b>",
            "<script>let tone = 'danger'</script><b class='btn {tone}'></b><select bind:value={tone}></select>",
            "<script>let value = 'danger'</script><b class='btn {value}'></b><select bind:value></select>",
            "<script>const tone = 'danger'</script>{#each x as tone}<b class='btn {tone}'></b>{/each}",
            "<script>const tone = 'danger'</script>{#await x then tone}<b class='btn {tone}'></b>{/await}",
            "<script>const tone = 'danger'</script>{#snippet a(tone)}<b class='btn {tone}'></b>{/snippet}",
            "<script>const tone = 'danger'</script><C let:tone><b class='btn {tone}'></b></C>",
            "<script>const a = x</script><b class='btn danger' {...a}></b>",
            "<script>const T = [{ tone: 'danger' }]</script>{#each T as t}<input bind:value={t.tone}><b class='btn {t.tone}'></b>{/each}",
        ],
    );
    let two = |script: &str, tag: &str| {
        let button = format!("<script>{script}</script><b class='btn {{tone}}'></b>");
        let page = format!("<script>import Btn from './Btn.svelte'</script>{tag}");
        read(&[("src/Btn.svelte", &button), ("src/A.svelte", &page)])
    };
    for script in [
        "export let tone = 'plain'",
        "export let tone;",
        "let { tone = 'plain', ...rest } = $props()",
        "let { tone = $bindable('plain') } = $props()",
        "let props = $props(); const tone = $derived(props.tone)",
        "let a = 'plain'; export { a as tone }; $: tone = a",
    ] {
        assert!(two(script, "<Btn tone='danger' />"), "{script}");
        assert!(
            two(script, "<Btn tone={on ? 'danger' : 'plain'} x={x} />"),
            "{script}"
        );
        for tag in [
            "<Btn tone={x} />",
            "<Btn tone='{x}' />",
            "<Btn {tone} />",
            "<Btn {...x} />",
            "<Btn bind:tone={x} />",
            "<Btn bind:tone />",
            "<Btn tone='danger' /><svelte:component this={Btn} tone={x} />",
        ] {
            assert!(!two(script, tag), "{script} {tag}");
        }
    }
    let main = (
        "src/main.js",
        "import { mount } from 'svelte'; import Btn from './Btn.svelte'; mount(Btn, { target: x, props: { tone: 'danger' } })",
    );
    let b = "<script>export let tone</script><b class='btn {tone}'></b>";
    assert!(read(&[("src/Btn.svelte", b), main]));
    let main = main.1.replace("'danger'", "x");
    assert!(!read(&[("src/Btn.svelte", b), ("src/main.js", &main)]));
}

#[test]
fn astro() {
    all(
        "a.astro",
        true,
        &[
            "---\nconst tone = on ? 'danger' : 'plain'\n---\n<b class={`btn ${tone}`}>it's {x}</b>",
            "---\nconst T = ['danger']\n---\n{T.map((tone) => <b class={`btn ${tone}`}>a</b>)}<style>.tone { a: b }</style>",
            "---\nconst tone = 'danger'\n---\n<b class:list={['btn', tone, { plain: x }]}></b>",
        ],
    );
    all(
        "a.astro",
        false,
        &[
            "---\nconst tone = x\n---\n<b class={`btn ${tone}`}></b>",
            "---\nconst { tone } = Astro.props\n---\n<b class={`btn ${tone}`}></b>",
            "---\nconst tone = Astro.url.hash\n---\n<b class:list={['btn', tone]}></b>",
        ],
    );
    let two = |script: &str, tag: &str| {
        let button = format!("---\n{script}\n---\n<b class={{`btn ${{tone}}`}}><slot /></b>");
        let page = format!("---\nimport Btn from '../ui/Btn.astro'\n---\n{tag}");
        read(&[("src/ui/Btn.astro", &button), ("src/pages/a.astro", &page)])
    };
    for script in [
        "const { tone = 'plain' } = Astro.props",
        "interface Props { tone?: 'plain' }\nconst { tone } = Astro.props as Props;",
        "const tone = Astro.props.tone ?? 'plain'",
    ] {
        assert!(two(script, "<Btn tone='danger'>a</Btn>"), "{script}");
        assert!(!two(script, "<Btn tone={x}>a</Btn>"), "{script}");
        assert!(!two(script, "<Btn {...x}>a</Btn>"), "{script}");
        assert!(!two(script, "<Btn {tone}>a</Btn>"), "{script}");
    }
}

#[test]
fn hostile_files_end() {
    for (piece, end) in [
        ("<B tone={", ""),
        ("<B tone={tone} {...tone}>{tone.map((tone) => ", ""),
        (
            "const B = ({ tone }) => <B tone={tone} />; <B tone={classes('btn', { tone })} />;\n",
            "",
        ),
        ("{#each tone as tone}", ""),
        (
            "export * from './a'; import { tone } from './b'; tone.tone = tone;\n",
            "",
        ),
        ("const { tone: { ", ""),
        ("tone.map(tone => tone.tone[tone]).filter(", ""),
        ("[tone, setTone] = useState(tone); setTone(tone); ", ""),
    ] {
        let text = format!("{}{end}", piece.repeat(1500));
        let script = format!("<script setup>{text}</script><template>{text}</template>");
        let start = std::time::Instant::now();
        let files = [
            ("a.tsx", text.as_str()),
            ("b.vue", &script),
            ("c.svelte", &script),
            ("b.astro", &text),
            ("d.html", &script),
            ("e.js", "classes('btn')"),
        ];
        let source = |f: &(&str, &str)| Source {
            path: f.0.into(),
            text: f.1.into(),
        };
        let options = Options {
            prune: Some(Prune {
                files: files.iter().map(source).collect(),
                keep: Vec::new(),
            }),
            ..Options::default()
        };
        compile(&[source(&("r.ubis.css", RECIPES))], &options);
        let took = start.elapsed();
        assert!(
            took < std::time::Duration::from_secs(8),
            "{piece}: {took:?}"
        );
    }
}

#[test]
fn values_written_into_tables() {
    let rows = "const T = { a: 'plain', b: 'plain' }; const rows = [{ tone: 'plain', other: x }]; \
        const nested = { a: { tone: 'plain', other: x } }; ";
    let all = |want: bool, texts: &[&str]| {
        for text in texts {
            let text = format!("{rows}{text}");
            assert_eq!(read(&[("a.tsx", &text)]), want, "{text}");
        }
    };
    let one = "; classes('btn', { tone: rows[0].tone }); classes('btn', { tone: T[k] }); \
        classes('btn', { tone: nested[k].tone })";
    let with = |texts: &[&str]| -> Vec<String> {
        let more = |t: &&str| format!("{t}{one}");
        texts.iter().map(more).collect()
    };
    let known = with(&[
        "T.a = 'danger'",
        "T[k] = on ? 'danger' : T.b",
        "delete T.a",
        "rows.push({ tone: 'danger', other: x })",
        "rows.push(...rows)",
        "rows.unshift({ tone: 'danger' }); rows.sort((a, b) => a.other - b.other).reverse()",
        "rows.splice(1, 0, { tone: 'danger' })",
        "rows.forEach((r) => { r.tone = 'danger'; r.other = x })",
        "for (const r of rows) r.tone = 'danger'",
        "const { a: r } = nested; r.tone = 'danger'",
        "const { [k]: r } = nested; r.tone = 'danger'",
        "const all = [...rows]; all[0].tone = 'danger'",
        "const o = { a: nested.a }; o.a.tone = 'danger'",
        "Object.assign(T, { a: 'danger' })",
        "const n = rows.reduce((a, r) => a + r.other, 0)",
        // Something else in the same object.
        "rows[0].other = x; nested.a.other = f(x)",
        "T.length = x",
        // Functions that give them.
        "const get = (k) => nested[k]; get(k).tone = 'danger'",
        "function get() { if (x) { return rows[0] } return rows[1] } const r = get(); r.tone = 'danger'",
    ]);
    all(true, &known.iter().map(String::as_str).collect::<Vec<_>>());
    let unknown = with(&[
        "T.a = x",
        "T.a += 'x'",
        "T[k] = x",
        "rows.push(x)",
        "rows.push(...x)",
        "rows.push({ tone: x })",
        "rows.fill(x)",
        "rows.forEach((r) => { r.tone = x })",
        "rows.toSorted((a, b) => { b.tone = x })",
        "for (const r of rows) r.tone = x",
        "const { [k]: r } = nested; r.tone = x",
        "const all = [...rows]; all[0].tone = x",
        "const o = { a: nested.a }; o.a.tone = x",
        "const o = {}; o.a = nested.a; o.a.tone = x",
        "Object.assign(T, x)",
        "Object.assign(T, { a: x })",
        "[T.a] = x",
        "({ a: T.a } = x)",
        "({ a: T.a = 'danger' } = x)",
        "const get = (k) => nested[k]; get(k).tone = x",
        "function get() { return rows[0] } const r = get(); r.tone = x",
        "rows.map((r) => r)[0].tone = x",
        "[rows].flatMap((r) => r)[0].tone = x",
        "const l = rows.reduce((a, r) => r, null); l.tone = x",
        "rows.reduce((a, r) => { r.tone = x; return a }, 0)",
    ]);
    all(
        false,
        &unknown.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    // What was written elsewhere ends up at this place.
    let moved = "const l = [{ tone: 'plain' }, { tone: 'plain' }]; l[1].tone = x; l.reverse(); \
        classes('btn', { tone: l[0].tone })";
    all(false, &[moved]);
    all(true, &[&moved.replace("l.reverse();", "")]);
}

#[test]
fn functions_that_are_given_away() {
    let state = "import { useState } from 'react'; ";
    let all = |want: bool, texts: &[&str]| {
        for text in texts {
            let text = text.replace("STATE", "const [tone, set] = useState('plain')");
            let text = format!("{state}{}", text.replace("USE", USE));
            assert_eq!(read(&[("a.tsx", &text)]), want, "{text}");
        }
    };
    let child = "const C = ({ onPick }) => <i onClick={() => onPick(GIVEN)} />;";
    for (given, want) in [("'danger'", true), ("x", false)] {
        let child = child.replace("GIVEN", given);
        for use_ in [
            "<C onPick={set} />",
            "<C onPick={(x) => set(x)} />",
            "<C {...{ onPick: set }} />",
        ] {
            let text =
                format!("{child} () => {{ STATE; return <>{use_}<b className={{USE}} /></> }}");
            all(want, &[&text]);
        }
        for hook in ["return { tone, set }", "return [tone, set] as const"] {
            let names = if hook.contains('[') {
                "[tone, set]"
            } else {
                "{ tone, set }"
            };
            let text = format!(
                "function useTone() {{ STATE; {hook} }} () => {{ const {names} = useTone(); \
                set({given}); return <b className={{USE}} /> }}"
            );
            all(want, &[&text]);
        }
        let text = format!("const T = {{ a: (tone) => USE }}; T.a({given})");
        all(want, &[&text]);
    }
    all(
        false,
        &[
            "() => { STATE; return <i onClick={set}><b className={USE} /></i> }",
            "() => { STATE; return <i onClick={(e) => set(e)}><b className={USE} /></i> }",
            "() => { STATE; f(set); return <b className={USE} /> }",
            "() => { STATE; f().then(set); return <b className={USE} /> }",
            "() => { STATE; set.call(null, x); return <b className={USE} /> }",
            "const o = {}; () => { STATE; o.set = set; o.set(x); return <b className={USE} /> }",
        ],
    );
}

#[test]
fn helpers_that_join_classes() {
    let shadcn = "import { clsx, type ClassValue } from 'clsx'; import { twMerge } from 'tailwind-merge'; \
        export function cn(...inputs: ClassValue[]) { return twMerge(clsx(inputs)); }";
    let with = |helper: &str, use_: &str| {
        let app = format!("import {{ cn }} from '@/lib/utils'; {use_}");
        read(&[("src/lib/utils.ts", helper), ("src/app.tsx", &app)])
    };
    for helper in [
        shadcn,
        "import clsx from 'clsx'; export const cn = (...a) => clsx(...a)",
        "export const cn = (...a: string[]) => a.filter(Boolean).join(' ');",
    ] {
        for (use_, want) in [
            ("<b className={cn('btn', on && 'danger')} />", true),
            ("<b className={cn('btn', on && 'danger')} />; cn(x)", true),
            ("<b className={cn(classes('btn'), 'danger')} />", true),
            (
                "<b className={cn(on && classes('btn'), ['danger'])} />",
                true,
            ),
            ("<b className={cn('btn', x)} />", false),
            ("<b className={cn('btn', ...x)} />", false),
            ("<b className={cn(classes('btn'), x)} />", false),
            (
                "<b className={cn('a', on && [classes('btn')], x)} />",
                false,
            ),
        ] {
            assert_eq!(with(helper, use_), want, "{helper} {use_}");
        }
    }
    let use_ = "<b className={cn('btn', 'danger')} />";
    for helper in [
        "import clsx from 'clsx'; export const cn = (...a) => clsx(a, x)",
        "import clsx from 'clsx'; export function cn(...a) { a.push(x); return clsx(a) }",
        "import clsx from './clsx'; export const cn = (...a) => clsx(a)",
        "export const cn = (...a) => a.map(f).join(' ')",
        "export const cn = (...a) => cn(...a)",
    ] {
        assert!(!with(helper, use_), "{helper}");
    }
    assert!(!read(&[(
        "a.tsx",
        "<b className={[classes('btn'), x].join(' ')} />"
    )]));
}

#[test]
fn text_between_tags() {
    all(
        "a.tsx",
        true,
        &["const tone = 'danger'; <p>Don't {x} it's (tone)</p>; <b className={USE}>It's</b>"],
    );
    let svelte = |text: &str| read(&[("a.svelte", text)]);
    assert!(svelte(
        "<script>const list = ['danger']</script>{#each list as tone}<b class='btn {tone}'>it's</b>{/each}<i/>"
    ));
    assert!(!svelte(
        "<script>const list = [x]</script>{#each list as tone}<b class='btn {tone}'>it's</b>{/each}<i/>"
    ));
}

#[test]
fn letters_of_several_bytes_between_tags() {
    for name in ["a.svelte", "a.vue", "a.html", "a.astro"] {
        read(&[(name, "\u{202e} \u{1f980}<b class='btn danger'>é</b>ü {x} ü")]);
    }
    all(
        "a.tsx",
        true,
        &["const tone = 'danger'; const été = tone; <b className={`btn ${été}`}>é</b>"],
    );
}
