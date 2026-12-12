import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
// @ts-expect-error
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

export default defineConfig(() => ({
  // Public base path. "/" for the dev server and Tauri; CI sets LOCUS_BASE=./ for GitHub Pages,
  // whose site lives under /<repo>/ (relative URLs also keep working behind a custom domain).
  base: process.env.LOCUS_BASE || "/",

  plugins: [react(), tailwindcss()],

  optimizeDeps: { entries: ["index.html", "tests/harness/math-input-harness.html"] },

  clearScreen: false,

  // The calculator and its user guide are separate pages.
  build: { rollupOptions: { input: { main: "index.html", guide: "guide.html" } } },

  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
}));
