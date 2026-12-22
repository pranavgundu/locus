import { useEffect, useState } from "react";
import { lastSessionVersion, restoreVersion, type VersionMeta } from "../io/versions";
import { postNotice } from "../lib/notice";
import { graphName, useGraph } from "../state/store";

/** An address that opens a graph of its own (a share link or a gallery example) is not an
 *  empty start, so it is read when the page loads, before the app clears it from the address. */
const OPENS_GRAPH = typeof location !== "undefined"
  && (location.hash.startsWith("#g=") || new URLSearchParams(location.search).has("example"));
const DISMISSED = "locus:restore-dismissed";

const dismissed = () => { try { return sessionStorage.getItem(DISMISSED) === "1"; } catch { return false; } };
const remember = () => { try { sessionStorage.setItem(DISMISSED, "1"); } catch { /* this page only */ } };

/** In a tab that opened empty, offers to bring back the graph the last tab left. Closing a tab
 *  already saves its graph to version history; this makes that findable without the menu. */
export function RestoreOffer() {
  const [offer, setOffer] = useState<VersionMeta | null>(null);
  useEffect(() => {
    if (OPENS_GRAPH || dismissed()) return;
    let live = true;
    void lastSessionVersion().then((v) => { if (live) setOffer(v); });
    return () => { live = false; };
  }, []);
  // Starting to work on something else withdraws the offer.
  useEffect(() => offer ? useGraph.subscribe((s, prev) => { if (s.rows !== prev.rows) setOffer(null); }) : undefined, [offer]);
  if (!offer) return null;
  const close = () => { remember(); setOffer(null); };
  return (
    <div role="status" data-restore-offer
      className="fixed bottom-4 left-1/2 z-50 flex max-w-[92vw] -translate-x-1/2 items-center gap-3 rounded border border-rule bg-chrome px-3 py-2 text-sm shadow-lg">
      <span className="truncate">Restore “{graphName(offer.title)}” from your last session?</span>
      <button className="rounded border px-2 py-0.5" onClick={() => {
        void restoreVersion(offer.id).then((error) => { if (error) postNotice(error); });
        close();
      }}>Restore</button>
      <button className="px-1 text-muted" aria-label="Dismiss" onClick={close}>✕</button>
    </div>
  );
}
