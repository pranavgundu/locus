import { useEffect, useState } from "react";
import { reflowAll } from "./components/fields";
import { createRoot } from "react-dom/client";
import { ready, retry } from "./mathfield";
import { App } from "./App";
import { restore, startAutosave } from "./io/autosave";
import { openSharedHash } from "./io/share";
import { postNotice } from "./lib/notice";
import { EMBED } from "./lib/embed";
import { parseLaunch } from "./lib/present";
import { applyLaunch } from "./state/launch";
import { registerOffline } from "./lib/offline";
import { applyTheme } from "./state/theme";
import { startVersionHistory } from "./io/versions";
import { startOpenedGraphs } from "./io/opened";
import { startDrops } from "./io/drop";
import { initTheme } from "./state/theme";
import { useGraph } from "./state/store";
import { cubeHalf, useScene } from "./engine/scene";
import { buildDocument } from "./engine/document";
import { needsSampling } from "./engine/viewport";
import { warmEngine } from "./engine/backend";
import "./index.css";

// Compile the engine and start its first worker while the editor and UI load.
warmEngine();

// Start loading the Latin Modern cuts early so the first edit is not set in a fallback face.
const fonts = ["21px", "italic 21px", "bold 21px"].map((f) => document.fonts.load(`${f} 'Latin Modern'`, "x"))
  .concat(["21px", "italic 21px"].map((f) => document.fonts.load(`${f} 'Latin Modern'`, "α")));

// `?perf` exposes the stores to scripts/bench/ux in development and production builds.
if (new URLSearchParams(location.search).has("perf")) Object.assign(window, { __locus: { useGraph, useScene, buildDocument, needsSampling, cubeHalf } });

initTheme();
// An embed shows the graph in its address and keeps nothing: no restored graph, autosave or history.
let opened: Promise<unknown>, restored: Promise<void> | null = null;
if (EMBED) {
  if (EMBED.theme) applyTheme(EMBED.theme);
  startDrops(false);
  opened = openExampleFromAddress(); // the guide embeds its examples as `?embed&example=<id>`
} else {
  const begin = () => {
    startAutosave();
    startVersionHistory();
    startOpenedGraphs();
    startDrops();
    return openExampleFromAddress();
  };
  // A graph too big for session storage arrives a moment later, and nothing is shown or saved before it.
  restored = restore();
  opened = restored ? restored.then(begin) : begin();
}
// `?play=1` and `?present=1` (or `&play=1` after a share link's graph) apply once the graph is open. The app only.
const launched = location.hash; // opening a link removes its fragment from the address
const launch = (search: string, hash: string) => { if (!EMBED) applyLaunch(parseLaunch(search, hash)); };
void Promise.allSettled([opened, restored ? restored.then(openSharedFromAddress) : openSharedFromAddress()]).then(() => launch(location.search, launched));
window.addEventListener("hashchange", () => { const hash = location.hash; void openSharedFromAddress().then(() => launch("", hash)); });
registerOffline(!!EMBED);

/** `#g=...` (a link from Share) opens that graph over the current one; version history keeps what
 *  it replaced. The fragment is then removed from the address, so reloading keeps whatever the
 *  graph has become. A link that cannot be read says so. */
async function openSharedFromAddress() {
  const hash = location.hash;
  const result = await openSharedHash(hash);
  if (result === null) return;
  // The app drops the link from its address so a reload keeps the graph; an embed keeps it, as that is all it has.
  if (!EMBED) history.replaceState(history.state, "", `${location.pathname}${location.search}`);
  if (result !== true) postNotice(result);
}

/** `?example=<id>` (the guide's gallery links) opens that example over the restored graph as one
 *  undo step, so Undo brings the previous graph back. The parameter is then removed from the
 *  address, so reloading keeps whatever the graph has become instead of reopening the example. */
function openExampleFromAddress(): Promise<unknown> {
  const params = new URLSearchParams(location.search);
  const id = params.get("example");
  if (id === null) return Promise.resolve();
  params.delete("example");
  const rest = params.toString();
  history.replaceState(history.state, "", `${location.pathname}${rest ? `?${rest}` : ""}${location.hash}`);
  // The example catalogue loads only when an address asks for one.
  return import("./guide/examples").then(({ exampleById, exampleDocument }) => {
    const example = exampleById(id);
    if (example) useGraph.getState().load(exampleDocument(example));
    else postNotice(`There is no example called “${id.slice(0, 60)}”.`);
  });
}
const fontsReady = Promise.allSettled(fonts);
function Bootstrap() {
  const [boot, setBoot] = useState<{ pending: boolean; error?: string }>({ pending: true });
  const start = (load: Promise<void>) => {
    setBoot({ pending: true });
    load.then(() => setBoot({ pending: false }), error => setBoot({ pending: false, error: String(error) }));
  };
  useEffect(() => { start(restored ? restored.then(() => ready) : ready); }, []);
  useEffect(() => { if (!boot.pending && !boot.error) void fontsReady.then(reflowAll); }, [boot]);
  if (boot.pending) return <div role="status" className="grid h-full place-items-center">Loading math editor…</div>;
  if (boot.error) return <div role="alert" className="grid h-full place-items-center p-6 text-center">
    <div><h1>The math editor did not load</h1><p>{boot.error}</p>
    <button className="mt-3 rounded border px-3 py-1" onClick={() => start(retry())}>Retry</button></div>
  </div>;
  return <App />;
}
createRoot(document.getElementById("root")!).render(<Bootstrap />);
