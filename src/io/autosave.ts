import { useGraph } from "../state/store";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, containAspect, squareUnits } from "../state/model";
import { postNotice } from "../lib/notice";
import { currentGraph } from "./current";
import { dropDraft, readDraft, sweepDrafts, writeDraft } from "./drafts";
import { readGraph, type SavedGraph } from "./schema";
import { currentDoc, saveVersion } from "./versions";

const KEY = "locus:autosave:v1";
/** Says that this tab's newest graph did not fit in session storage and is a draft (drafts.ts):
 *  which one, and since when. A draft older than that is from before the last copy under `KEY`. */
const DRAFT_KEY = "locus:draft:v1";
type Mark = { doc: string; since: number };
/** Longest wait for a draft before the app opens without it. */
const DRAFT_TIMEOUT_MS = 8000;

function readMark(): Mark | null {
  try {
    const mark = JSON.parse(sessionStorage.getItem(DRAFT_KEY) ?? "null") as Mark | null;
    return mark && typeof mark.doc === "string" && typeof mark.since === "number" ? mark : null;
  } catch { return null; }
}

/** Restore this tab's graph after a reload, if any. Runs before the first render.
 *  Each tab keeps its own graph in sessionStorage, so tabs never overwrite each other.
 *  A graph too big for that comes back a moment later: wait for the promise, when there is one,
 *  before saving or showing anything. It never rejects. */
export function restore(): Promise<void> | null {
  restoreSession();
  const mark = readMark();
  return mark && restoreDraft(mark);
}

async function restoreDraft(mark: Mark) {
  let graph: SavedGraph | null = null;
  try {
    const draft = await Promise.race([readDraft(mark.doc), new Promise<null>((resolve) => { setTimeout(() => resolve(null), DRAFT_TIMEOUT_MS); })]);
    if (draft && draft.at >= mark.since) graph = readSavedGraph(JSON.parse(draft.text));
  } catch { /* reported below */ }
  if (graph) applySavedGraph(graph);
  else postNotice("The newest copy of this graph could not be read, so this may be an older one. Version history in the File menu may have a later copy.");
}

function restoreSession() {
  let legacy: string | null = null;
  let saved: unknown;
  try {
    const raw = sessionStorage.getItem(KEY) ?? (legacy = localStorage.getItem(KEY));
    saved = JSON.parse(raw ?? "null");
  } catch { return; }
  const parsed = readSavedGraph(saved);
  if (!parsed) return;
  applySavedGraph(parsed);
  // Restore runs before autosave subscribes. Transfer the shared copy now,
  // even if the user reloads without editing. Keep it if the write fails.
  if (legacy !== null) {
    try {
      sessionStorage.setItem(KEY, legacy);
      if (localStorage.getItem(KEY) === legacy) localStorage.removeItem(KEY);
    } catch { /* the original copy is still available */ }
  }
}

/** A sound document, or what is sound of a damaged one, with default bounds. */
export const readSavedGraph = (value: unknown): SavedGraph | null => readGraph(value)?.graph ?? null;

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

/** Quiet time before a save, and the longest a stream of changes (a spinning cube, a playing
 *  slider) can put one off. */
const DEBOUNCE_MS = 500, MAX_WAIT_MS = 2000;
let timer = 0;
let stopped = false;
/** Something changed since the last save that landed. */
let dirty = false;
/** Counts changes, so a draft that lands late does not pass for the edits made since. */
let edits = 0;
/** When the oldest unsaved change was made. */
let waitingSince = 0;
/** The drafts this page may delete: a duplicated tab starts from its original's, which is not its own. */
const ownDrafts = new Set<string>();

/** Save this tab's graph shortly after every change, so a reload keeps it.
 *  A failed write keeps the last successful snapshot and reports the failure. */
function save() {
  window.clearTimeout(timer); timer = 0; waitingSince = 0;
  if (!dirty) return;
  const text = JSON.stringify(currentGraph());
  try { sessionStorage.setItem(KEY, text); }
  catch (e) { saveDraft(text, e); return; }
  dirty = false;
  forgetDraft();
  saved();
}

const saved = () => { if (useGraph.getState().saveState.status !== "idle") useGraph.setState({ saveState: { status: "idle", message: null } }); };
/** The message is whole sentences; the banner adds buttons that save the graph as a file and try again. */
function failed(error: unknown) {
  const full = /quota/i.test(`${(error as Error)?.name} ${(error as Error)?.message}`);
  useGraph.setState({ saveState: { status: "error", message: full
    ? "This graph is too big to autosave. Save it as a file to keep it."
    : "This browser is not letting Locus autosave. Save the graph as a file to keep it." } });
}

/** Session storage holds about 5 MB; IndexedDB has room for a graph that does not fit. */
function saveDraft(text: string, error: unknown) {
  if (typeof indexedDB === "undefined") { failed(error); return; }
  const doc = currentDoc(), seen = edits, at = Date.now(), before = readMark(), first = before?.doc !== doc;
  const mark = () => { try { sessionStorage.setItem(DRAFT_KEY, JSON.stringify({ doc, since: at } satisfies Mark)); return true; } catch { return false; } };
  const marked = !first || mark();
  ownDrafts.add(doc);
  writeDraft({ doc, at, text }).then(() => {
    if (!marked && edits === seen) {
      // Not even room for the mark: the older copy it replaces makes some.
      try { sessionStorage.removeItem(KEY); } catch { /* reported by the next save */ }
      mark();
    }
    if (edits === seen) dirty = false;
    saved();
    // Closing the tab leaves only version history, so a graph this big is there from the start.
    if (!first) return;
    void saveVersion();
    if (before && ownDrafts.delete(before.doc)) void dropDraft(before.doc).catch(() => {});
    void sweepDrafts().catch(() => {});
  }, () => failed(error));
}

/** The graph fits in session storage again (or is another one): its draft is out of date. */
function forgetDraft() {
  const mark = readMark();
  if (!mark) return;
  try { sessionStorage.removeItem(DRAFT_KEY); } catch { return; }
  if (ownDrafts.delete(mark.doc)) void dropDraft(mark.doc).catch(() => {});
}

/** Retry the pending save now, for example after a transient quota error cleared. */
export function retry() {
  if (stopped) return;
  save();
}

/** Save this tab's graph shortly after every change. */
export function startAutosave() {
  stopped = false;
  dirty = false;
  waitingSince = 0;
  const mark = readMark();
  if (mark) {
    if (mark.doc === currentDoc()) ownDrafts.add(mark.doc);
    // A duplicated tab: its original goes on changing that draft, so this copy needs its own.
    else { dirty = true; save(); }
  }
  const unsubscribe = useGraph.subscribe((s, prev) => {
    // Opening or resizing an aspect-locked tab adjusts its view to the canvas; that is not an edit.
    const viewEdited = s.view !== prev.view && s.view !== s.layoutView;
    if (s.rows === prev.rows && s.settings === prev.settings && s.title === prev.title && !viewEdited && s.mode === prev.mode && s.camera === prev.camera) return;
    dirty = true;
    edits++;
    const now = Date.now();
    waitingSince ||= now;
    window.clearTimeout(timer);
    timer = window.setTimeout(save, Math.max(0, Math.min(DEBOUNCE_MS, waitingSince + MAX_WAIT_MS - now)));
  });
  // A draft takes a moment to land, so leaving before it has (or when nothing can be stored) asks first.
  const leaving = (e: BeforeUnloadEvent) => { save(); if (dirty) e.preventDefault(); };
  window.addEventListener("beforeunload", leaving);
  window.addEventListener("pagehide", save);
  return () => {
    stopped = true; unsubscribe(); window.clearTimeout(timer);
    window.removeEventListener("beforeunload", leaving); window.removeEventListener("pagehide", save);
  };
}
