// The service worker of the web app (not the desktop app, which is offline already). The build
// (pwa.ts) puts two constants in front of this file: VERSION, which changes whenever any shipped
// file does, and FILES, the paths to keep, relative to the worker's own address.
//
// Every version keeps its own cache. A new worker installs beside the running one and waits, so an
// open tab never mixes files of two versions; the page asks it to take over (see src/lib/offline.ts)
// and only then are older caches deleted.
const CACHE = `locus-${VERSION}`;
const scope = self.registration.scope;
const absolute = (path) => new URL(path, scope).href;
const known = new Set(FILES.map(absolute));

self.addEventListener("install", (event) => {
  // `reload` skips the HTTP cache, so a new version never precaches a stale copy of a file.
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES.map((path) => new Request(absolute(path), { cache: "reload" })))));
});

self.addEventListener("activate", (event) => {
  event.waitUntil((async () => {
    for (const name of await caches.keys()) if (name.startsWith("locus-") && name !== CACHE) await caches.delete(name);
    await self.clients.claim(); // the first visit is controlled, so it works offline at once
  })());
});

self.addEventListener("message", (event) => {
  if (event.data === "skipWaiting") self.skipWaiting();
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  if (url.origin !== location.origin || !url.href.startsWith(scope)) return;
  if (request.mode === "navigate") {
    // Only the calculator's own page (with any ?query). The guide beside it and everything else go to the network.
    const root = new URL(scope).pathname;
    if (url.pathname !== root && url.pathname !== `${root}index.html`) return;
    event.respondWith(caches.match(absolute("./"), { cacheName: CACHE }).then((hit) => hit || fetch(request)));
    return;
  }
  const bare = url.origin + url.pathname;
  if (known.has(bare)) {
    event.respondWith(caches.match(bare, { cacheName: CACHE }).then((hit) => hit || fetch(request)));
  } else if (bare.endsWith(".wasm")) {
    // The engine build the page did not prefer (it falls back to it) is kept once it has been fetched.
    event.respondWith(caches.open(CACHE).then(async (cache) => {
      const hit = await cache.match(bare);
      if (hit) return hit;
      const response = await fetch(request);
      if (response.ok) await cache.put(bare, response.clone());
      return response;
    }));
  }
});
