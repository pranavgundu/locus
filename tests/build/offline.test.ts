// Updating the offline copy while tabs on older versions are still open (src/offline/worker.js, src/lib/offline.ts).
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { serviceWorkerSource } from "../../pwa";

const scope = "https://example.org/";
const source = readFileSync(new URL("../../src/offline/worker.js", import.meta.url), "utf8");

/** The Cache API, in creation order as browsers list it. */
function cacheStorage() {
  const all = new Map<string, Map<string, string>>();
  const url = (r: string | Request) => (typeof r === "string" ? r : r.url);
  const open = async (name: string) => {
    const entries = all.get(name) ?? all.set(name, new Map()).get(name)!;
    return {
      addAll: async (requests: Request[]) => { for (const r of requests) entries.set(r.url, name); },
      put: async (r: string | Request) => { entries.set(url(r), name); },
      match: async (r: string | Request) => (entries.has(url(r)) ? new Response(entries.get(url(r))) : undefined),
    };
  };
  return {
    open,
    keys: async () => [...all.keys()],
    delete: async (name: string) => all.delete(name),
    match: async (r: string | Request, options?: { cacheName?: string }) => {
      for (const name of options?.cacheName ? [options.cacheName] : all.keys()) {
        const hit = await (await open(name)).match(r);
        if (hit) return hit;
      }
    },
  };
}

/** One deployed version of the worker, whose only hashed file is `assets/<name>.js`. */
function version(name: string, caches: ReturnType<typeof cacheStorage>) {
  const on: Record<string, (event: any) => void> = {};
  const self = { registration: { scope }, clients: { claim: async () => {} }, skipWaiting() {}, addEventListener: (type: string, fn: any) => { on[type] = fn; } };
  const script = serviceWorkerSource(["index.html", `assets/${name}.js`], () => name, source);
  new Function("self", "caches", "location", "fetch", script)(self, caches, new URL(scope), async () => new Response("404"));
  const run = async (type: string) => { let done: Promise<unknown> = Promise.resolve(); on[type]({ waitUntil: (p: Promise<unknown>) => { done = p; } }); await done; };
  return {
    install: () => run("install"),
    activate: () => run("activate"),
    async get(path: string) {
      let answer: Promise<Response> | undefined;
      on.fetch({ request: new Request(scope + path), respondWith: (p: Promise<Response>) => { answer = p; } });
      return (await answer)?.text();
    },
  };
}

test("tabs on the two versions before an update still get their files, and no more are kept", async () => {
  const caches = cacheStorage();
  const made = [];
  for (const name of ["a", "b", "c", "d"]) {
    const v = version(name, caches);
    await v.install();
    await v.activate();
    made.push(v);
  }
  const current = made[3];
  expect(await current.get("assets/c.js")).toStartWith("locus-");
  expect(await current.get("assets/b.js")).toStartWith("locus-");
  expect(await current.get("assets/a.js")).toBe("404");
  expect(await caches.keys()).toHaveLength(3);
});

test("a version that never took over does not push out one in use, and a newer install is left alone", async () => {
  const caches = cacheStorage();
  const [a, b, c, d, e] = ["a", "b", "c", "d", "e"].map((name) => version(name, caches));
  await a.install(); await a.activate();
  await b.install(); await b.activate();
  await c.install(); // replaced while waiting
  await d.install();
  await e.install(); // still installing when d takes over
  await d.activate();
  expect(await d.get("assets/a.js")).toStartWith("locus-");
  expect(await d.get("assets/b.js")).toStartWith("locus-");
  expect(await d.get("assets/c.js")).toBe("404");
  expect(await caches.keys()).toHaveLength(4); // a, b, d, e
});

test("Reload works in a tab whose new version another tab already switched to", async () => {
  const before = { navigator: globalThis.navigator, location: globalThis.location, document: globalThis.document, prod: process.env.PROD };
  let reloads = 0;
  const posted: string[] = [];
  const waiting = { state: "installed", postMessage: (m: string) => posted.push(m) };
  const set = (name: string, value: unknown) => Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
  try {
    process.env.PROD = "1";
    set("navigator", { serviceWorker: { controller: {}, addEventListener() {}, register: async () => ({ waiting, addEventListener() {} }) } });
    set("location", { protocol: "https:", reload: () => reloads++ });
    set("document", { readyState: "complete", addEventListener() {} });
    const offline = await import("../../src/lib/offline?second-tab" as string);
    offline.registerOffline(false);
    await new Promise((resolve) => setTimeout(resolve, 0));
    offline.applyUpdate();
    expect([posted, reloads]).toEqual([["skipWaiting"], 0]);
    waiting.state = "activated";
    offline.applyUpdate();
    expect(reloads).toBe(1);
  } finally {
    set("navigator", before.navigator); set("location", before.location); set("document", before.document);
    if (before.prod === undefined) delete process.env.PROD; else process.env.PROD = before.prod;
  }
});
