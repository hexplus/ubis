import { svelte } from "@sveltejs/vite-plugin-svelte";
import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";
import ubis from "vite-plugin-ubis";
import solid from "vite-plugin-solid";

export default defineConfig({
  base: "./",
  plugins: [ubis({ binary: "../../target/release/ubis" }), vue(), svelte(), solid({ include: ["**/solid.jsx"] })],
  build: {
    rollupOptions: { input: ["vue.html", "svelte.html", "solid.html", "sibujs.html"] },
  },
});
