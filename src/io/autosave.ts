import { useGraph } from "../state/store";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, containAspect, squareUnits } from "../state/model";
import { recoverSavedGraph, validSavedGraph, type SavedGraph } from "./saved-graph";

const KEY = "locus:autosave:v1";

/** Restore this tab's graph after a reload, if any. Runs before the first render.
 *  Each tab keeps its own graph in sessionStorage, so tabs never overwrite each other. */
export function restore() {
  let saved: unknown = null;
  try { saved = JSON.parse(sessionStorage.getItem(KEY) ?? takeLegacy() ?? "null"); } catch { return; }
  // A save with a sound document but an unrestorable viewport recovers its rows and
  // title with default bounds, instead of dropping the graph for one bad field.
  const parsed = readSavedGraph(saved);
  if (parsed) applySavedGraph(parsed);
}

/** Earlier builds kept one graph shared by every tab in localStorage. The first tab
 *  to open after the update adopts it, and the shared copy is removed. */
function takeLegacy() {
  try {
    const legacy = localStorage.getItem(KEY);
    localStorage.removeItem(KEY);
    return legacy;
  } catch { return null; }
}

/** A sound document, or the rows and title of a damaged one with default bounds. */
export function readSavedGraph(value: unknown): SavedGraph | null {
  return validSavedGraph(value) ? value : recoverSavedGraph(value);
}

export function applySavedGraph(parsed: SavedGraph) {
  // As the store's `load` does: with square axes the saved box is fitted to this plot, so circles stay round.
  const { width, height } = useGraph.getState().graphSize;
  const settings = { ...DEFAULT_SETTINGS, ...parsed.settings };
  const view = squareUnits(settings) && width > 0 && height > 0 ? containAspect(parsed.view, width, height) : parsed.view;
  useGraph.setState({
    title: parsed.title,
    // Playback never resumes on its own.
    rows: parsed.rows.map((r) => (r.kind === "expression" ? { ...r, playing: false } : r)),
    settings,
    view,
    camera: parsed.camera ?? DEFAULT_CAMERA,
    mode: parsed.mode === "3d" ? "3d" : "2d",
    // The old document's row ids and ticker mean nothing in the new one (as in the store's `load`).
    tickerRunning: false, tickerError: null, selection: [], focus: null, active: null, lastEdit: null, layoutView: undefined,
  });
}

let timer = 0;
let stopped = false;
let dirty = false;

/** Save this tab's graph shortly after every change, so a reload keeps it.
 *  A failed write keeps the last successful snapshot and reports the failure. */
function save() {
  window.clearTimeout(timer); timer = 0;
  if (!dirty) return;
  const s = useGraph.getState();
  const snapshot: SavedGraph = { title: s.title, rows: s.rows, settings: s.settings, view: s.view, mode: s.mode, camera: s.camera };
  try {
    sessionStorage.setItem(KEY, JSON.stringify(snapshot));
    dirty = false;
    if (s.saveState.status !== "idle") useGraph.setState({ saveState: { status: "idle", message: null } });
  } catch (e) {
    // Keep the last good snapshot in storage; the error stays visible until a retry lands.
    useGraph.setState({ saveState: { status: "error", message: e instanceof Error ? e.message : String(e) } });
  }
}

/** Retry the pending save now, for example after a transient quota error cleared. */
export function retry() {
  if (stopped) return;
  window.clearTimeout(timer);
  save();
}

/** Save this tab's graph shortly after every change. */
export function startAutosave() {
  stopped = false;
  dirty = false;
  const saveNow = () => { window.clearTimeout(timer); save(); };
  const unsubscribe = useGraph.subscribe((s, prev) => {
    // Opening or resizing an aspect-locked tab adjusts its view to the canvas; that is not an edit.
    const viewEdited = s.view !== prev.view && s.view !== s.layoutView;
    if (s.rows === prev.rows && s.settings === prev.settings && s.title === prev.title && !viewEdited && s.mode === prev.mode && s.camera === prev.camera) return;
    dirty = true;
    window.clearTimeout(timer);
    timer = window.setTimeout(saveNow, 500);
  });
  window.addEventListener("pagehide", saveNow);
  return () => { stopped = true; unsubscribe(); window.clearTimeout(timer); window.removeEventListener("pagehide", saveNow); };
}
