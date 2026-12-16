// Build-time pieces of the web app's presence outside the page: the service worker that keeps it
// working offline and the link-preview tags (the manifest is public/manifest.webmanifest). Vite plugin at the bottom.
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve, sep } from "node:path";
import type { Plugin } from "vite";

/** Where the calculator is served from; link previews need absolute addresses. `LOCUS_SITE_URL` overrides it
 *  (a fork, a custom domain, a staging site). Keep in step with SHARE_SITE in src/io/share.ts. */
export const DEFAULT_SITE = "https://locus.gundu.dev/";

const DESCRIPTION = "A graphing calculator for the web and the desktop: 2D and 3D graphs, calculus, statistics, and Desmos-compatible.";

/** Open Graph and Twitter tags. A share link keeps its graph in the address fragment, which no server sees, so
 *  every link previews as the same card. */
export function socialTags(site: string) {
  const root = site.endsWith("/") ? site : `${site}/`;
  const meta = (key: string, name: string, content: string) => ({ tag: "meta", attrs: { [key]: name, content }, injectTo: "head" as const });
  return [
    meta("name", "description", DESCRIPTION),
    meta("property", "og:type", "website"),
    meta("property", "og:site_name", "Locus"),
    meta("property", "og:title", "Locus"),
    meta("property", "og:description", DESCRIPTION),
    meta("property", "og:url", root),
    meta("property", "og:image", `${root}social.png`),
    meta("property", "og:image:width", "1200"),
    meta("property", "og:image:height", "630"),
    meta("property", "og:image:alt", "Locus, a graphing calculator, beside a butterfly curve."),
    meta("name", "twitter:card", "summary_large_image"),
    meta("name", "twitter:title", "Locus"),
    meta("name", "twitter:description", DESCRIPTION),
    meta("name", "twitter:image", `${root}social.png`),
  ];
}

/** Which built files the worker keeps. `files` are paths relative to the output folder. The guide (a separate
 *  site), the gallery pictures (only the guide shows them), the link-preview card and the worker itself are left out, and so is the engine
 *  build the page does not prefer: it is fetched only as a fallback, and the worker keeps it if that happens. */
export function precacheFiles(files: string[], leaveOut: Iterable<string> = []): string[] {
  const skip = new Set(leaveOut);
  return files.filter((f) => !f.startsWith("guide/") && !f.startsWith("gallery/") && f !== "sw.js" && f !== "social.png" && !skip.has(f)).sort();
}

/** The worker: its version constants, then src/offline/worker.js. `./` stands for the page itself. */
export function serviceWorkerSource(files: string[], contents: (file: string) => Buffer | string, worker: string): string {
  const hash = createHash("sha256");
  for (const f of files) hash.update(f).update(contents(f));
  hash.update(worker);
  const list = files.map((f) => (f === "index.html" ? "./" : f));
  return `const VERSION = ${JSON.stringify(hash.digest("hex").slice(0, 12))};\nconst FILES = ${JSON.stringify(list, null, 1)};\n${worker}`;
}

const walk = (dir: string): string[] => readdirSync(dir).flatMap((name) => {
  const path = join(dir, name);
  return statSync(path).isDirectory() ? walk(path) : [path];
});

export function pwa(): Plugin {
  let outDir = "dist";
  let root = process.cwd();
  const simdSources = new Set<string>(); // built names of the SIMD engine
  const plainSources = new Set<string>();
  return {
    name: "locus-pwa",
    apply: "build",
    configResolved(config) { outDir = config.build.outDir; root = config.root; },
    transformIndexHtml: () => socialTags(process.env.LOCUS_SITE_URL || DEFAULT_SITE),
    generateBundle(_options, bundle) {
      for (const [name, asset] of Object.entries(bundle)) {
        if (asset.type !== "asset" || !name.endsWith(".wasm")) continue;
        const sources: string[] = (asset as { originalFileNames?: string[] }).originalFileNames ?? [];
        if (sources.some((s) => s.includes("wasm-simd/"))) simdSources.add(name);
        else if (sources.some((s) => s.includes("locus_wasm_bg"))) plainSources.add(name);
      }
    },
    // After the files are written, so the public folder (icons, favicon) is in the list too.
    closeBundle() {
      const out = resolve(root, outDir);
      let all: string[];
      try { all = walk(out).map((f) => relative(out, f).split(sep).join("/")); } catch { return; }
      // Mirror src/engine/backend/wasm.ts: the plain engine unless the build asked for SIMD.
      const preferSimd = process.env.VITE_LOCUS_WASM === "simd" && simdSources.size > 0;
      const files = precacheFiles(all, preferSimd ? plainSources : simdSources);
      const worker = readFileSync(join(root, "src/offline/worker.js"), "utf8");
      writeFileSync(join(out, "sw.js"), serviceWorkerSource(files, (f) => readFileSync(join(out, f)), worker));
    },
  };
}
