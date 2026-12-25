import { examples } from "./examples.js";

const $ = (id) => document.getElementById(id);
const [styles, html, select, property, width, preview, mark, answer] = ["styles", "html", "select", "property", "width", "preview", "mark", "answer"].map($);
const states = [...document.querySelectorAll(".states input")];

/** An element with a class and contents; text is never read as HTML. */
function make(tag, className, ...contents) {
  const e = document.createElement(tag);
  if (className) e.className = className;
  e.append(...contents);
  return e;
}

// --- asking ------------------------------------------------------------------
const PATIENCE = 5000;
let worker;
let ready = false;
let running = null; // the question being worked on
let waiting = null; // the newest one after it
let count = 0;

function start() {
  worker = new Worker(new URL("worker.js", import.meta.url), { type: "module" });
  worker.onerror = () => problem("The playground could not start in this browser.");
  worker.onmessage = ({ data }) => {
    if (data.ready) {
      ready = true;
      next();
    } else if (data.broken) {
      problem(`Ubis could not be loaded: ${data.broken}`);
    } else if (running?.id === data.id) {
      clearTimeout(running.timer);
      running = null;
      if (data.error) problem(`Ubis failed on this, which is a bug: ${data.error}`);
      else show(data.answer);
      next();
    }
  };
}

function next() {
  if (!ready || running || !waiting) return;
  const question = waiting;
  waiting = null;
  const timer = setTimeout(() => {
    worker.terminate();
    [ready, running] = [false, null];
    start();
    problem("This took too long, so Ubis stopped. Change something to try again.");
  }, PATIENCE);
  running = { id: ++count, timer };
  worker.postMessage({ id: count, question });
}

function problem(text) {
  answer.replaceChildren(make("p", "answer__headline", text));
}

// --- the question --------------------------------------------------------------
/** Ubis wants to know what is around the element; a part gets a page. */
const page = () => (/<html[\s>]/i.test(html.value) ? html.value : `<html><head></head><body>${html.value}</body></html>`);

function refresh() {
  const view = preview.contentWindow;
  const dark = matchMedia("(prefers-color-scheme: dark)").matches;
  const on = states.filter((s) => s.checked).map((s) => s.value);
  // A pressed element is under the pointer, and the keyboard shows the focus.
  const state = [...on, ...(on.includes("active") ? ["hover"] : []), ...(on.includes("focus") ? ["focus-visible"] : [])];
  waiting = {
    styles: styles.value,
    html: page(),
    select: select.value.trim(),
    property: property.value.trim(),
    state: [...new Set(state)],
    media: ["screen", `width: ${view.innerWidth}px`, `height: ${view.innerHeight}px`, `prefers-color-scheme: ${dark ? "dark" : "light"}`],
  };
  next();
}
let timer;
const soon = () => {
  clearTimeout(timer);
  timer = setTimeout(refresh, 120);
};

// --- the preview -----------------------------------------------------------------
let css = "";
function draw() {
  preview.srcdoc = `<!doctype html>${page()}`;
}
preview.addEventListener("load", () => {
  const inside = preview.contentDocument;
  dress();
  inside.addEventListener("click", (e) => {
    e.preventDefault(); // links stay here
    if (e.target === inside.documentElement) return;
    select.value = path(e.target);
    point();
    refresh();
  });
  inside.addEventListener("scroll", point);
  refresh();
});

function dress() {
  const inside = preview.contentDocument;
  if (!inside?.head) return;
  let sheet = inside.getElementById("ubis-playground");
  if (!sheet) {
    sheet = inside.createElement("style");
    sheet.id = "ubis-playground";
    inside.head.append(sheet);
  }
  if (sheet.textContent !== css) sheet.textContent = css;
  point();
}

function chosen() {
  try {
    return preview.contentDocument.querySelector(select.value.trim());
  } catch {
    return null;
  }
}

/** A frame around the element, outside of the page so that it changes nothing in it. */
function point() {
  const e = chosen();
  mark.hidden = !e;
  if (!e) return;
  const box = e.getBoundingClientRect();
  Object.assign(mark.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
}

/** A selector for this element only. */
function path(e) {
  const inside = e.ownerDocument;
  const steps = [];
  for (; e && e !== inside.documentElement; e = e.parentElement) {
    if (/^[a-z][\w-]*$/i.test(e.id) && inside.querySelectorAll(`#${e.id}`).length === 1) {
      steps.unshift(`#${e.id}`);
      break;
    }
    if (e === inside.body) {
      steps.unshift("body");
      break;
    }
    steps.unshift(`${e.localName}:nth-child(${[...e.parentElement.children].indexOf(e) + 1})`);
  }
  return steps.join(" > ");
}

// --- the answer --------------------------------------------------------------------
const editors = { styles, html };

function goTo(place) {
  const [file, line] = place.split(":");
  const editor = editors[file];
  if (!editor) return;
  const lines = editor.value.split("\n");
  const from = lines.slice(0, line - 1).reduce((n, l) => n + l.length + 1, 0);
  editor.focus();
  editor.setSelectionRange(from, from + (lines[line - 1] ?? "").length);
  editor.scrollTop = (line - 3) * parseFloat(getComputedStyle(editor).lineHeight);
}

function link(place) {
  const [file, line] = place.split(":");
  if (!editors[file]) return make("span", "", "generated");
  const b = make("button", "place", `${file === "html" ? "HTML" : "CSS"}, line ${line}`);
  b.type = "button";
  b.addEventListener("click", () => goTo(place));
  return b;
}

const tones = { wins: "wins", "wins when it applies": "maybe", undecided: "maybe", overridden: "loses", "cannot apply": "loses" };

function candidate(c) {
  const role = make("span", `badge ${tones[c.role]}`, c.role);
  const declaration = make("code", "candidate__declaration", `${c.property}: ${c.value}${c.important ? " !important" : ""}`);
  const item = make("li", `candidate ${tones[c.role]}`, make("div", "candidate__head", role, declaration, link(c.source)));
  item.append(make("code", "candidate__selector", c.selector));
  const notes = [
    c.specificity && `specificity ${c.specificity}`,
    ...c.conditions.map((x) => `under ${x}`),
    c.because,
    !c.certainWrite && "may not touch this property, depending on writing mode and direction",
  ];
  item.append(make("p", "candidate__notes", notes.filter(Boolean).join(" · ")));
  return item;
}

/** Where a value comes from, if there is more to it than the winner. */
function traced(v, property) {
  const from = (t) => [t.kind === "inherited" ? ", inherited from " : ", set on ", make("code", "", t.from.element), " ", link(t.from.source)];
  const out = [];
  if (v.kind === "inherited" || (v.kind === "set" && v.variables.length))
    out.push(make("p", "", make("code", "", property), " is ", make("code", "", v.text), ...(v.checked ? [] : [", if browsers take it"]), ...from(v)));
  else if (v.kind === "default") out.push(make("p", "", "The browser's default for ", make("code", "", v.default), " counts."));
  else if (v.kind === "initial") out.push(make("p", "", "It has its initial value."));
  for (const t of v.variables) {
    const rest = t.kind === "open" ? [` is open: ${t.open}`] : t.from ? [" is ", make("code", "", t.text), ...from(t)] : [" is not defined there"];
    out.push(make("p", "", make("code", "", t.name), ...rest));
  }
  return out;
}

function explain(x) {
  if (x.error) return [make("p", "answer__headline", x.error)];
  const [first] = x.candidates;
  const headline = make("p", "answer__headline");
  let more = "";
  if (x.answer === "wins") headline.append(make("code", "", `${first.property}: ${first.value}`), " wins.");
  else if (x.answer === "unset") {
    headline.append("Nothing here sets ", make("code", "", x.property), ".");
    if (x.value.kind === "open") more = "It is inherited, or the browser's default.";
  } else if (x.answer === "depends") {
    headline.append("It depends.");
    more = "The first of these that applies wins.";
  } else {
    headline.append("Ubis cannot tell.");
    more = "Something here is outside of what it knows, so another declaration may win.";
  }
  const out = [headline];
  if (more) out.push(make("p", "", more));
  const e = chosen();
  if (e && !states.some((s) => s.checked)) {
    const value = preview.contentWindow.getComputedStyle(e).getPropertyValue(x.property);
    if (value) out.push(make("p", "", "Your browser computes: ", make("code", "browser", value)));
  }
  out.push(...traced(x.value, x.property));
  const live = x.candidates.filter((c) => c.role !== "cannot apply");
  const never = x.candidates.filter((c) => c.role === "cannot apply");
  if (live.length) out.push(make("ul", "list", ...live.map(candidate)));
  if (x.importsNotLoaded) out.push(make("p", "", "An @import is not loaded here, and may set it too."));
  if (never.length) out.push(make("details", "", make("summary", "", `${never.length} that cannot apply`), make("ul", "list", ...never.map(candidate))));
  return out;
}

function finding(d) {
  const at = d.locations[0];
  const item = make("li", `finding ${d.severity}`, make("strong", "finding__title", `${d.severity === "info" ? "note" : d.severity} ${d.code}: ${d.message}`));
  if (at) item.append(" ", link(`${at.file}:${at.line}`));
  for (const text of [...d.notes, d.help].filter(Boolean)) item.append(make("p", "finding__note", text));
  return item;
}

let marks = { styles: new Map(), html: new Map() };
function show(a) {
  // With errors there is no new CSS, and the preview keeps the last.
  if (a.css !== null) css = a.css;
  dress();
  $("output-panel").hidden = !a.extended;
  $("output").textContent = a.css ?? "Nothing, until the errors are fixed.";
  $("findings-panel").hidden = !a.findings.length;
  $("findings").replaceChildren(...a.findings.map(finding));
  if (a.more) $("findings").append(make("li", "", `and ${a.more} more`));
  marks = { styles: new Map(), html: new Map() };
  for (const d of [...a.findings].reverse()) {
    const at = d.locations[0];
    marks[at?.file]?.set(at.line, d.severity);
  }
  Object.keys(editors).forEach(number);

  const names = new Set([...css.matchAll(/(?:^|[;{\s])(-{0,2}[a-z][\w-]*)\s*:(?=[^{}]*[;}])/gi)].map((m) => m[1]));
  $("properties").replaceChildren(...[...names].sort().map((n) => Object.assign(make("option", ""), { value: n })));

  if (a.explanation) answer.replaceChildren(...explain(a.explanation));
  else if (a.css === null) problem("Fix the errors first.");
  else problem("Click an element in the preview, and name a property.");
}

// --- the editors ----------------------------------------------------------------------
function number(name) {
  const lines = $(`${name}-lines`);
  const total = editors[name].value.split("\n").length;
  lines.replaceChildren(
    ...Array.from({ length: Math.min(total, 5000) }, (_, i) => {
      const severity = marks[name].get(i + 1);
      return make("div", severity ? `line ${severity}` : "line", String(i + 1));
    }),
  );
  lines.scrollTop = editors[name].scrollTop;
}
for (const [name, editor] of Object.entries(editors)) {
  editor.addEventListener("scroll", () => ($(`${name}-lines`).scrollTop = editor.scrollTop));
  editor.addEventListener("input", () => {
    number(name);
    if (name === "html") draw();
    else soon();
  });
}
for (const input of [select, property]) input.addEventListener("input", () => (point(), soon()));
states.forEach((s) => s.addEventListener("change", refresh));
function resize() {
  preview.style.width = `${width.value}px`;
  $("width-value").textContent = `${width.value}px`;
}
width.addEventListener("input", () => (resize(), point(), soon()));
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", soon);

// --- examples and links -------------------------------------------------------------------
const LIMIT = 500_000;
const through = (bytes, stream) => new Blob([bytes]).stream().pipeThrough(stream);

async function pack(value) {
  const packed = await new Response(through(JSON.stringify(value), new CompressionStream("deflate-raw"))).arrayBuffer();
  let text = "";
  for (const b of new Uint8Array(packed)) text += String.fromCharCode(b);
  return btoa(text).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

async function unpack(text) {
  const bytes = Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
  const reader = through(bytes, new DecompressionStream("deflate-raw")).getReader();
  const decoder = new TextDecoder();
  let out = "";
  for (let part; !(part = await reader.read()).done; ) {
    out += decoder.decode(part.value, { stream: true });
    // A short link can unpack to gigabytes.
    if (out.length > LIMIT) throw new Error("too long");
  }
  return JSON.parse(out);
}

function open(saved) {
  const text = (key) => (typeof saved[key] === "string" ? saved[key] : "");
  [styles, html, select, property].forEach((e) => (e.value = text(e.id)));
  const on = Array.isArray(saved.states) ? saved.states : [];
  states.forEach((s) => (s.checked = on.includes(s.value)));
  const wanted = Number(saved.width);
  width.value = wanted >= 200 && wanted <= 1400 ? wanted : Math.max(200, Math.min(1400, $("stage").clientWidth));
  resize();
  marks = { styles: new Map(), html: new Map() };
  Object.keys(editors).forEach(number);
  draw();
}

async function fromAddress() {
  const text = location.hash.slice(1);
  if (!text) return open(examples[0]);
  try {
    open(await unpack(text));
    $("example").value = "";
  } catch {
    open(examples[0]);
    problem("This link is damaged. Here is an example instead.");
  }
}

const share = $("share");
share.addEventListener("click", async () => {
  const on = states.filter((s) => s.checked).map((s) => s.value);
  const saved = { styles: styles.value, html: html.value, select: select.value, property: property.value, states: on, width: Number(width.value) };
  history.replaceState(null, "", `#${await pack(saved)}`);
  try {
    await navigator.clipboard.writeText(location.href);
    share.textContent = "Copied";
  } catch {
    share.textContent = "It is in the address bar";
  }
  setTimeout(() => (share.textContent = "Copy link"), 2000);
});

$("example").append(Object.assign(make("option", "", "From a link"), { value: "", hidden: true }));
$("example").append(...examples.map((x, i) => Object.assign(make("option", "", x.title), { value: String(i) })));
$("example").value = "0";
$("example").addEventListener("change", (e) => {
  history.replaceState(null, "", location.pathname + location.search);
  open(examples[Number(e.target.value)]);
});
addEventListener("hashchange", fromAddress);

start();
fromAddress();
