import { lazy, Suspense } from "react";

// The 3D renderer (WebGL2 meshes, camera, its shaders) is only needed once a graph is in 3D mode,
// so it loads on demand as its own chunk; 2D, the default, never pays for it.
const load = () => import("./Space").then((m) => ({ default: m.Plot3D }));
const Space = lazy(load);

// Fetch the chunk once the page is idle so switching to 3D later is instant.
if (typeof window !== "undefined") setTimeout(() => void load(), 2000);

export function LazyPlot3D() {
  return <Suspense fallback={null}><Space /></Suspense>;
}
