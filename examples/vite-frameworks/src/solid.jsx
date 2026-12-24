import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import "./generated/ubis.css";

function App() {
  const [tone, setTone] = createSignal("");
  const [large, setLarge] = createSignal(false);
  return (
    <>
      <button id="static" class="button danger lg">Static</button>
      <button id="dynamic" class={`button ${tone()}`} classList={{ lg: large() }}>
        Dynamic
      </button>
      <button id="set-danger" onClick={() => setTone("danger")}>danger</button>
      <button id="toggle-size" onClick={() => setLarge((l) => !l)}>size</button>
    </>
  );
}

render(() => <App />, document.getElementById("app"));
