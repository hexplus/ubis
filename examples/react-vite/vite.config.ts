import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import ubis from "vite-plugin-ubis";

export default defineConfig({ base: "./", plugins: [ubis({ binary: "../../target/release/ubis" }), react()] });
