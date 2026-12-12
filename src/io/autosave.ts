import { useGraph } from "../state/store";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS } from "../state/model";
import { recoverSavedGraph, validSavedGraph, type SavedGraph } from "./saved-graph";

const KEY = "locus:autosave:v1";

/** Restore the last session in this browser, if any. Runs before the first render. */
export function restore() {
  let saved: unknown = null;
  try { saved = JSON.parse(localStorage.getItem(KEY) ?? "null"); } catch { return; }
  // A save with a sound document but an unrestorable viewport recovers its rows and
  // title with default bounds, instead of dropping the graph for one bad field.
  const parsed = readSavedGraph(saved);
  if (parsed) applySavedGraph(parsed);
}

/** A sound document, or the rows and title of a damaged one with default bounds. */
export function readSavedGraph(value: unknown): SavedGraph | null {
  return validSavedGraph(value) ? value : recoverSavedGraph(value);
}

export function applySavedGraph(parsed: SavedGraph) {
  useGraph.setState({
    title: parsed.title,
    // Playback never resumes on its own.
    rows: parsed.rows.map((r) => (r.kind === "expression" ? { ...r, playing: false } : r)),
    settings: { ...DEFAULT_SETTINGS, ...parsed.settings },
    view: parsed.view,
    camera: parsed.camera ?? DEFAULT_CAMERA,
    mode: parsed.mode === "3d" ? "3d" : "2d",
  });
}

let timer = 0;
let stopped = false;
let dirty = false;
let lastRevision = 0;

function readRevision() {
  try {
    const value = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return value && Number.isSafeInteger(value.revision) && value.revision >= 0 ? value.revision : 0;
  } catch { return 0; }
}

/** Save shortly after every change. Browser storage only: this is per-device, not sync.
 *  A failed write keeps the last successful snapshot and reports the failure. */
function save() {
  window.clearTimeout(timer); timer = 0;
  if (!dirty) return;
  const s = useGraph.getState();
  // Another tab may have saved since this tab's last successful write. Do not
  // replace its newer document with an older dirty snapshot.
  const currentRevision = readRevision();
  if (currentRevision !== lastRevision) {
    if (s.saveState.status !== "conflict") {
      useGraph.setState({ saveState: { status: "conflict", message: "Another tab saved a newer graph. This tab’s changes were not saved." } });
    }
    return;
  }
  const revision = lastRevision + 1;
  const snapshot: SavedGraph = { title: s.title, rows: s.rows, settings: s.settings, view: s.view, mode: s.mode, camera: s.camera, revision };
  try {
    localStorage.setItem(KEY, JSON.stringify(snapshot));
    lastRevision = revision;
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

/** Save shortly after every change. Browser storage only: this is per-device, not sync. */
export function startAutosave() {
  stopped = false;
  dirty = false;
  lastRevision = readRevision();
  const saveNow = () => { window.clearTimeout(timer); save(); };
  const unsubscribe = useGraph.subscribe((s, prev) => {
    // Opening or resizing an aspect-locked tab adjusts its view to the canvas.
    // A layout-only adjustment must not race with edits in another tab.
    const viewEdited = s.view !== prev.view && s.view !== s.layoutView;
    if (s.rows === prev.rows && s.settings === prev.settings && s.title === prev.title && !viewEdited && s.mode === prev.mode && s.camera === prev.camera) return;
    dirty = true;
    window.clearTimeout(timer);
    timer = window.setTimeout(saveNow, 500);
  });
  window.addEventListener("pagehide", saveNow);
  return () => { stopped = true; unsubscribe(); window.clearTimeout(timer); window.removeEventListener("pagehide", saveNow); };
}
