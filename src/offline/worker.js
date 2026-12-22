// The service worker of the web app (not the desktop app, which is offline already).
const CACHE = `locus-${VERSION}`;
const scope = self.registration.scope;
const absolute = (path) => new URL(path, scope).href;
const known = new Set(FILES.map(absolute));
// Written into a version's cache when it takes over, to tell it from one that never did.
const ACTIVATED = absolute("__activated__");

self.addEventListener("install", (event) => {
  // `reload` skips the HTTP cache, so a new version never precaches a stale copy of a file.
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES.map((path) => new Request(absolute(path), { cache: "reload" })))));
});

self.addEventListener("activate", (event) => {
  event.waitUntil((async () => {
    // A tab left open on an older version still asks for that version's files (lazy chunks, the engine's
    // worker), so the last two versions that took over are kept. Caches made after this one belong to a
    // newer version still installing.
    const names = (await caches.keys()).filter((name) => name.startsWith("locus-"));
    const older = names.slice(0, Math.max(0, names.indexOf(CACHE)));
    const used = [];
    for (const name of older) if (await caches.match(ACTIVATED, { cacheName: name })) used.push(name);
    // Versions from before the mark existed have none: keep the newest.
    const keep = new Set((used.length ? used : older).slice(-2));
    for (const name of older) if (!keep.has(name)) await caches.delete(name);
    await (await caches.open(CACHE)).put(ACTIVATED, new Response(""));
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
      const hit = (await cache.match(bare)) || (await caches.match(bare));
      if (hit) return hit;
      const response = await fetch(request);
      if (response.ok) await cache.put(bare, response.clone());
      return response;
    }));
  } else if (bare.startsWith(absolute("assets/"))) {
    // A hashed file of an older version, for a tab still running it.
    event.respondWith(caches.match(bare).then((hit) => hit || fetch(request)));
  }
});
