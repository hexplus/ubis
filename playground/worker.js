// Works out answers beside the page, which stays responsive and can give up on it.
import { ask } from "./ubis.js";

const module = fetch(new URL("ubis.wasm", import.meta.url)).then(async (r) => {
  if (!r.ok) throw new Error(`ubis.wasm: ${r.status}`);
  return WebAssembly.compile(await r.arrayBuffer());
});
module.then(
  () => postMessage({ ready: true }),
  (e) => postMessage({ broken: e.message }),
);

onmessage = async ({ data: { id, question } }) => {
  try {
    postMessage({ id, answer: ask(await module, question) });
  } catch (e) {
    postMessage({ id, error: e.message });
  }
};
