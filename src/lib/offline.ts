import { isTauri } from "@tauri-apps/api/core";

/** Whether this page should keep itself for offline use (the service worker, src/offline/worker.js). Not in
 *  development, not in the desktop app (which is offline already), and not in an embed: embeds keep nothing. */
export function offlineEligible(o: { production: boolean; embed: boolean; desktop: boolean; protocol: string; supported: boolean }): boolean {
  return o.production && !o.embed && !o.desktop && o.supported && (o.protocol === "https:" || o.protocol === "http:");
}

let waiting: ServiceWorker | null = null;
let reloading = false;
const listeners = new Set<() => void>();

/** A new version is installed and waiting for the page to take it. */
export const updateReady = () => waiting !== null;
export function subscribeUpdate(fn: () => void): () => void {
  listeners.add(fn);
  return () => { listeners.delete(fn); };
}
const offer = (worker: ServiceWorker) => { waiting = worker; listeners.forEach((fn) => fn()); };

/** Switch to the waiting version and reload into it. Until then this tab keeps the files it started with. */
export function applyUpdate() {
  if (!waiting) return;
  // Another tab may have switched already: no further controllerchange will come here.
  if (waiting.state !== "installed") return location.reload();
  reloading = true;
  waiting.postMessage("skipWaiting");
}

export function registerOffline(embed: boolean) {
  const supported = typeof navigator !== "undefined" && "serviceWorker" in navigator;
  if (!offlineEligible({ production: import.meta.env.PROD, embed, desktop: isTauri(), protocol: location.protocol, supported })) return;
  const worker = navigator.serviceWorker;
  worker.addEventListener("controllerchange", () => { if (reloading) location.reload(); });
  const start = () => {
    worker.register(`${import.meta.env.BASE_URL}sw.js`).then((registration) => {
      // A version found while another controls the page waits for the user; the very first install does not.
      const watch = (installing: ServiceWorker | null) => installing?.addEventListener("statechange", function () {
        if (this.state === "installed" && worker.controller) offer(this);
      });
      if (registration.waiting && worker.controller) offer(registration.waiting);
      registration.addEventListener("updatefound", () => watch(registration.installing));
      // A tab left open for days still looks for a new version when it is shown again.
      document.addEventListener("visibilitychange", () => { if (!document.hidden) void registration.update().catch(() => {}); });
    }, () => { /* no offline copy; the app itself is unaffected */ });
  };
  if (document.readyState === "complete") start(); else addEventListener("load", start, { once: true });
}
