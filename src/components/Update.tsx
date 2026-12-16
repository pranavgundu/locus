import { useSyncExternalStore } from "react";
import { applyUpdate, subscribeUpdate, updateReady } from "../lib/offline";

/** Offered when a new version of the web app has been downloaded in the background. */
export function UpdateOffer() {
  const ready = useSyncExternalStore(subscribeUpdate, updateReady);
  if (!ready) return null;
  return (
    <div role="status" data-update-offer
      className="fixed bottom-4 right-4 z-50 flex max-w-[92vw] items-center gap-3 rounded border border-rule bg-chrome px-3 py-2 text-sm shadow-lg">
      <span>A new version of Locus is ready.</span>
      <button className="rounded border px-2 py-0.5" onClick={applyUpdate}>Reload</button>
    </div>
  );
}
