import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
// @ts-expect-error
import process from "node:process";
import { webPolicy } from "./csp";
import { pwa } from "./pwa";
const host = process.env.TAURI_DEV_HOST;

/** Production pages only: the dev server needs inline scripts and a websocket for hot reload. */
const contentSecurityPolicy = () => ({
  name: "locus-csp",
  apply: "build" as const,
  transformIndexHtml: () => [{ tag: "meta", attrs: { "http-equiv": "Content-Security-Policy", content: webPolicy }, injectTo: "head-prepend" as const }],
});

export default defineConfig(() => ({
  // Public base path. "/" for the dev server and Tauri; CI sets LOCUS_BASE=./ for GitHub Pages,
  // whose site lives under /<repo>/ (relative URLs also keep working behind a custom domain).
  base: process.env.LOCUS_BASE || "/",

  plugins: [react(), tailwindcss(), contentSecurityPolicy(), pwa()],

  optimizeDeps: { entries: ["index.html", "tests/harness/input.html"] },

  clearScreen: false,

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
