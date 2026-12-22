import { lazy, Suspense, useEffect, useState } from "react";
import { Boundary } from "../components/Boundary";

// The 3D renderer (WebGL2 meshes, camera, its shaders) is only needed once a graph is in 3D mode,
// so it loads on demand as its own chunk; 2D, the default, never pays for it.
const load = () => import("./Space").then((m) => ({ default: m.Plot3D }));

// Fetch the chunk once the page is idle so switching to 3D later is instant.
if (typeof window !== "undefined") setTimeout(() => void load().catch(() => {}), 2000);

// `lazy` remembers a failed download for good, so a retry needs a new one.
let Space = lazy(load);

export function LazyPlot3D() {
  const [, setAttempt] = useState(0);
  return (
    <Boundary fallback={(error, reset) => <Unavailable error={error} retry={() => { Space = lazy(load); setAttempt((n) => n + 1); reset(); }} />}>
      <Suspense fallback={null}><Space /></Suspense>
    </Boundary>
  );
}

/** The 3D view failed, most often because it could not be downloaded: only the graph's own area says so,
 *  and it tries again by itself once the connection is back. */
function Unavailable({ error, retry }: { error: Error; retry: () => void }) {
  useEffect(() => {
    addEventListener("online", retry);
    return () => removeEventListener("online", retry);
  });
  const button = "mx-1 mt-3 rounded border border-rule px-3 py-1 hover:bg-hover";
  // Browsers word a failed download differently, but all of them name the module.
  const download = /module|import|fetch/i.test(error.message);
  return (
    <div role="alert" className="grid h-full place-items-center bg-graph p-6 text-center">
      <div className="max-w-sm">
        <p>{download ? "The 3D view could not be downloaded." : "The 3D view stopped working."}</p>
        <p className="mt-1 text-sm italic text-muted">{download ? "Check your connection. Your expressions are safe, and 2D still works." : error.message}</p>
        <button className={button} onClick={retry}>Try again</button>
        {/* Some browsers keep a failed download until the page is reloaded. */}
        <button className={button} onClick={() => location.reload()}>Reload</button>
      </div>
    </div>
  );
}
