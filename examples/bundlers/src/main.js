import "./generated/ubis.css";
import { classes } from "./generated/recipes.js";

const plain = document.querySelector("#plain");
const helper = document.querySelector("#helper");
let tone;
let large = false;

function show() {
  plain.className = `button ${tone ?? ""} ${large ? "lg" : ""}`;
  helper.className = classes("button", { tone, size: large ? "lg" : "md" });
}

document.querySelector("#set-danger").onclick = () => {
  tone = "danger";
  show();
};
document.querySelector("#toggle-size").onclick = () => {
  large = !large;
  show();
};
show();
