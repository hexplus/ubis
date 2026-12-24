import { button, div, mount, signal } from "sibujs";
import "./generated/ubis.css";

function App() {
  const [tone, setTone] = signal("");
  const [large, setLarge] = signal(false);
  return div([
    button({ id: "static", class: "button danger lg" }, "Static"),
    button({ id: "dynamic", class: () => `button ${tone()} ${large() ? "lg" : ""}` }, "Dynamic"),
    button({ id: "set-danger", on: { click: () => setTone("danger") } }, "danger"),
    button({ id: "toggle-size", on: { click: () => setLarge(!large()) } }, "size"),
  ]);
}

mount(App, document.getElementById("app"));
