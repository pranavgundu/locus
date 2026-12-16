// The web build's offline worker, manifest and link-preview tags (pwa.ts), checked on a real build.
import { afterAll, describe, expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { precacheFiles, serviceWorkerSource, socialTags } from "../../pwa";
import { offlineEligible } from "../../src/lib/offline";

const root = new URL("../../", import.meta.url).pathname;
const build = (outDir: string, env: Record<string, string> = {}) =>
  execFileSync("node", ["node_modules/vite/bin/vite.js", "build", "--outDir", outDir, "--emptyOutDir"], { cwd: root, stdio: "ignore", env: { ...process.env, ...env } });
const dirs: string[] = [];
const temp = () => { const d = mkdtempSync(join(tmpdir(), "locus-pwa-")); dirs.push(d); return d; };
afterAll(() => dirs.forEach((d) => rmSync(d, { recursive: true, force: true })));

describe("pure parts", () => {
  test("link-preview tags carry an absolute card address, from the site given", () => {
    const tags = socialTags("https://example.org/locus");
    const content = (name: string) => tags.find((t) => t.attrs.property === name || t.attrs.name === name)?.attrs.content;
    expect(content("og:image")).toBe("https://example.org/locus/social.png");
    expect(content("twitter:image")).toBe("https://example.org/locus/social.png");
    expect(content("twitter:card")).toBe("summary_large_image");
    expect(content("og:url")).toBe("https://example.org/locus/");
  });
  test("the worker keeps the app, not the guide, the gallery or the engine it does not prefer", () => {
    const files = ["index.html", "assets/a.js", "assets/plain.wasm", "assets/simd.wasm", "gallery/x.webp", "guide/index.html", "sw.js", "social.png"];
    expect(precacheFiles(files, ["assets/simd.wasm"])).toEqual(["assets/a.js", "assets/plain.wasm", "index.html"]);
  });
  test("the version follows the files, and the worker source is valid script", () => {
    const worker = "// worker";
    const source = (body: string) => serviceWorkerSource(["index.html", "a.js"], (f) => (f === "a.js" ? body : "<html>"), worker);
    expect(source("1")).toBe(source("1"));
    expect(source("1")).not.toBe(source("2"));
    expect(source("1")).toContain('"./"'); // the page itself
    expect(() => new Function(source("1"))).not.toThrow();
  });
  test("only the production web page registers it", () => {
    const base = { production: true, embed: false, desktop: false, protocol: "https:", supported: true };
    expect(offlineEligible(base)).toBe(true);
    for (const patch of [{ production: false }, { embed: true }, { desktop: true }, { protocol: "tauri:" }, { protocol: "file:" }, { supported: false }]) {
      expect(offlineEligible({ ...base, ...patch })).toBe(false);
    }
  });
  test("the manifest names icons that exist", () => {
    const manifest = JSON.parse(readFileSync(join(root, "public/manifest.webmanifest"), "utf8"));
    expect(manifest.start_url).toBe("./");
    expect(manifest.display).toBe("standalone");
    const sizes = manifest.icons.map((i: { sizes: string }) => i.sizes);
    expect(sizes).toContain("192x192");
    expect(sizes).toContain("512x512");
    for (const icon of manifest.icons) expect(existsSync(join(root, "public", icon.src))).toBe(true);
  });
});

describe("production build", () => {
  const out = temp();
  build(out, { LOCUS_BASE: "./" });
  const html = readFileSync(join(out, "index.html"), "utf8");
  const worker = readFileSync(join(out, "sw.js"), "utf8");
  const list: string[] = JSON.parse(/const FILES = (\[[^\]]*\]);/.exec(worker)![1]);

  test("index.html has the Open Graph and Twitter tags and the manifest", () => {
    for (const tag of ['property="og:title"', 'property="og:image" content="https://locus.gundu.dev/social.png"', 'name="twitter:card" content="summary_large_image"']) expect(html).toContain(tag);
    expect(html).toContain('rel="manifest" href="./manifest.webmanifest"');
    expect(existsSync(join(out, "social.png"))).toBe(true);
  });
  test("the card address follows LOCUS_SITE_URL", () => {
    const other = temp();
    build(other, { LOCUS_SITE_URL: "https://fork.example/app/" });
    expect(readFileSync(join(other, "index.html"), "utf8")).toContain('content="https://fork.example/app/social.png"');
  }, 60_000);
  test("the worker lists the page, every script and one engine, and no gallery or guide file", () => {
    expect(list).toContain("./");
    const built = readdirSync(join(out, "assets"));
    for (const f of built.filter((f) => /\.(js|css|woff2)$/.test(f))) expect(list).toContain(`assets/${f}`);
    expect(list.filter((f) => /locus_wasm_bg.*\.wasm$/.test(f))).toHaveLength(1);
    expect(list.filter((f) => /mathfield_wasm_bg.*\.wasm$/.test(f))).toHaveLength(1);
    expect(list.some((f) => f.startsWith("gallery/") || f.startsWith("guide/") || f === "sw.js")).toBe(false);
    for (const f of list) if (f !== "./") expect(existsSync(join(out, f))).toBe(true);
  });
  test("the preferred engine is the plain build, as the loader's default is", () => {
    const engine = list.find((f) => /locus_wasm_bg/.test(f))!;
    expect(readFileSync(join(out, engine)).length).toBe(readFileSync(join(root, "src/wasm/locus_wasm_bg.wasm")).length);
  });
});
