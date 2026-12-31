import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import "./generated/ubis.css";
import { classes, type Recipes } from "./generated/recipes.js";

type Tone = NonNullable<Recipes["button"]["tone"]>;
const tones: Tone[] = ["primary", "secondary", "danger"];

function App() {
  const [tone, setTone] = useState<Tone>();
  const [large, setLarge] = useState(false);
  return (
    <>
      {/* The classes can be written by hand; no helper is needed. */}
      <button id="plain" className={`button ${tone ?? ""} ${large ? "lg" : ""}`}>
        Plain classes
      </button>
      <button id="helper" className={classes("button", { tone, size: large ? "lg" : "md" })}>
        Typed helper
      </button>
      <button id="checkout" className={classes("checkout-button", { density: "compact" })}>
        Check out
      </button>
      <fieldset>
        {tones.map((t) => (
          <button key={t} id={`set-${t}`} onClick={() => setTone(t)}>
            {t}
          </button>
        ))}
        <button id="toggle-size" onClick={() => setLarge((l) => !l)}>
          toggle size
        </button>
      </fieldset>
    </>
  );
}

// @ts-expect-error A value that is not in the contract does not type-check.
classes("button", { tone: "purple" });

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
