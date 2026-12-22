/**
 * Version history: copies of the graph kept in IndexedDB, so earlier states survive closing
 * the tab, opening another file or clearing the graph, and every tab can bring back any of them.
 *
 * A version is saved while a graph is being edited (at most every two minutes), when the tab
 * is hidden or closed, and just before anything replaces the whole graph: clearing it,
 * opening a file, importing, opening an example or restoring another version. Saving is best
 * effort and never gets in the way of editing or of the tab's own autosave; what is kept is
 * thinned over time (see policy.ts).
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import { DEFAULT_TITLE, onBeforeReplace, useGraph } from "../state/store";
import { DEFAULT_SETTINGS } from "../state/model";
import { currentGraph } from "./current";
import { readGraph, type SavedGraph } from "./schema";
import { hashText, isStarter, previewOf, versionsToDrop, type VersionMeta } from "./policy";

export type { VersionMeta } from "./policy";

const DB = "locus-versions", META = "meta", GRAPHS = "graphs";
/** This tab's document id lives with its autosave, so a reload continues the same history. */
const DOC_KEY = "locus:doc:v1";
/** Set while a page is using that id. A reload clears it on the way out; a duplicated tab copies
 *  it, since the original is still there, and takes an id of its own. */
const LIVE_KEY = "locus:doc:live";
const lockName = (doc: string) => `locus-doc:${doc}`;
export const VERSION_INTERVAL_MS = 2 * 60_000;

let database: Promise<IDBDatabase> | null = null;
/** The open database, for a write that cannot wait for `open`. */
let connection: IDBDatabase | null = null;
function open(): Promise<IDBDatabase> {
  database ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => {
      const db = request.result;
      db.createObjectStore(META, { keyPath: "id", autoIncrement: true }).createIndex("doc", "doc");
      db.createObjectStore(GRAPHS);
    };
    request.onsuccess = () => {
      connection = request.result;
      connection.onclose = () => { connection = null; database = null; };
      resolve(connection);
    };
    request.onerror = () => reject(request.error);
    request.onblocked = () => reject(new Error("version history is open in an older tab"));
  }).catch((error) => { database = null; throw error; });
  return database;
}
const done = (tx: IDBTransaction) => new Promise<void>((resolve, reject) => {
  tx.oncomplete = () => resolve();
  tx.onerror = tx.onabort = () => reject(tx.error ?? new Error("version history write failed"));
});
const result = <T>(request: IDBRequest<T>) => new Promise<T>((resolve, reject) => {
  request.onsuccess = () => resolve(request.result);
  request.onerror = () => reject(request.error);
});

const newDocId = () => (crypto.randomUUID?.() ?? `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`);
let docId = "";
export function currentDoc(): string {
  if (docId) return docId;
  try { docId = claimedDoc(sessionStorage) ?? ""; } catch { /* storage blocked: this page only */ }
  if (!docId) setDoc(newDocId());
  return docId;
}
/** The id this tab's storage hands on to a new page, unless the page that wrote it is still open. */
export function claimedDoc(storage: Pick<Storage, "getItem" | "setItem">): string | null {
  const id = storage.getItem(LIVE_KEY) ? null : storage.getItem(DOC_KEY);
  storage.setItem(LIVE_KEY, "1");
  return id;
}
/** Marks this page's graph as open, for other tabs to see (`openElsewhere`). */
let release: (() => void) | undefined;
function hold(id: string) {
  release?.();
  // Resolving before the lock is granted releases it as soon as it is.
  const until = new Promise<void>((done) => { release = done; });
  void globalThis.navigator?.locks?.request(lockName(id), { mode: "shared" }, () => until).catch(() => {});
}
/** Tells which graphs other tabs have open right now. */
async function openElsewhere(): Promise<(id: string) => boolean> {
  const held = new Set((await globalThis.navigator?.locks?.query())?.held?.map((l) => l.name));
  return (id) => id !== docId && held.has(lockName(id));
}
function setDoc(id: string) {
  docId = id;
  hold(id);
  try { sessionStorage.setItem(DOC_KEY, id); } catch { /* storage blocked: this page only */ }
}

/** The newest text saved for each graph in this tab, so an unchanged graph is not saved twice. */
const lastSaved = new Map<string, string>();
/** Writes run one after another, so a later version never lands before an earlier one. */
let queue: Promise<unknown> = Promise.resolve();
let lastAt = 0;
let dirty = false;
/** Whether the last version asked for is in storage. */
let landed = false;

/**
 * Save the graph as it is now, unless it is untouched or the same as its newest version.
 * The document is read at once; only the write is asynchronous. A page that is going away says
 * `leaving`: the write is then issued whole before this returns, as nothing later would run.
 */
export function saveVersion(leaving = false): Promise<void> {
  const graph = currentGraph();
  dirty = false;
  if (isStarter(graph, DEFAULT_TITLE)) return queue.then(() => undefined);
  const text = JSON.stringify(graph), hash = hashText(text), doc = currentDoc();
  if (lastSaved.get(doc) === hash) return queue.then(() => { landed = true; });
  lastAt = Date.now();
  const meta: Omit<VersionMeta, "id"> = { doc, at: lastAt, title: graph.title, rows: graph.rows.length, preview: previewOf(graph.rows), bytes: text.length * 2, hash };
  if (leaving && connection) {
    const tx = connection.transaction([META, GRAPHS], "readwrite");
    // An id made here, above every generated one, as there is no time to be told the next.
    const id = lastAt * 1000 + Math.floor(Math.random() * 1000);
    tx.objectStore(META).add({ ...meta, id });
    tx.objectStore(GRAPHS).put(text, id);
    tx.commit?.();
    return done(tx).then(() => { lastSaved.set(doc, hash); landed = true; }, () => { dirty = true; landed = false; });
  }
  const write = async () => {
    const db = await open();
    // The newest version of this graph may come from before a reload.
    const newest = await newestOf(db, doc);
    if (newest?.hash === hash) { lastSaved.set(doc, hash); landed = true; return; }
    const put = async () => {
      const tx = db.transaction([META, GRAPHS], "readwrite");
      const id = await result(tx.objectStore(META).add(meta));
      tx.objectStore(GRAPHS).put(text, id);
      await done(tx);
    };
    try { await put(); }
    catch (error) {
      // Out of space: make room by thinning harder, then try once more.
      if ((error as DOMException)?.name !== "QuotaExceededError") throw error;
      await prune(db, true);
      await put();
    }
    // Only a write that landed counts as saved; a failed one is retried by the next save.
    lastSaved.set(doc, hash);
    landed = true;
    await prune(db);
  };
  // A failed write leaves the graph unsaved, so the next hide or close tries again.
  const run = queue.then(write).catch((error) => { dirty = true; landed = false; console.warn("Version history:", error); });
  queue = run;
  return run;
}

/** After a replaced graph was handed to version history: whether it can be found there. */
export async function versionKept(): Promise<boolean> {
  await queue;
  return landed;
}

async function newestOf(db: IDBDatabase, doc: string): Promise<VersionMeta | undefined> {
  const metas = await result<VersionMeta[]>(db.transaction(META).objectStore(META).index("doc").getAll(doc));
  return metas.reduce<VersionMeta | undefined>((a, b) => (!a || b.at > a.at || (b.at === a.at && b.id > a.id) ? b : a), undefined);
}

async function prune(db: IDBDatabase, harder = false) {
  const metas = await result<VersionMeta[]>(db.transaction(META).objectStore(META).getAll());
  const drop = versionsToDrop(metas, Date.now());
  // Out of space: also let go of the oldest quarter of what would be kept.
  if (harder) for (const m of metas.filter((m) => !drop.has(m.id)).sort((a, b) => a.at - b.at).slice(0, Math.ceil(metas.length / 4))) drop.add(m.id);
  if (!drop.size) return;
  const tx = db.transaction([META, GRAPHS], "readwrite");
  for (const id of drop) { tx.objectStore(META).delete(id); tx.objectStore(GRAPHS).delete(id); }
  await done(tx);
}

/** Every saved version, newest first. */
export async function listVersions(): Promise<VersionMeta[]> {
  await queue;
  const db = await open();
  const metas = await result<VersionMeta[]>(db.transaction(META).objectStore(META).getAll());
  return metas.sort((a, b) => b.at - a.at || b.id - a.id);
}

/** A graph is only offered back if it was left this recently. */
const OFFER_MAX_AGE_MS = 14 * 24 * 60 * 60_000;

/**
 * The newest version from an earlier tab, for a tab that opened empty: closing a tab leaves its
 * graph here, and a new tab should say so. Nothing when this tab already holds a graph, or when
 * the newest version is old. A graph still open in another tab was not left, so it is passed over. Never restores anything itself.
 */
export async function lastSessionVersion(): Promise<VersionMeta | null> {
  if (typeof indexedDB === "undefined" || !isStarter(currentGraph(), DEFAULT_TITLE)) return null;
  const mine = currentDoc();
  try {
    const open = await openElsewhere();
    const latest = (await listVersions()).find((v) => v.doc !== mine && !open(v.doc));
    return latest && Date.now() - latest.at < OFFER_MAX_AGE_MS ? latest : null;
  } catch { return null; }
}

/**
 * Replace the graph with a saved version, as one step that Undo takes back. The current
 * graph is saved first, and later edits continue the restored graph's own history.
 */
export async function restoreVersion(id: number): Promise<string | null> {
  const db = await open();
  const tx = db.transaction([META, GRAPHS]);
  const [meta, text] = await Promise.all([result<VersionMeta | undefined>(tx.objectStore(META).get(id)), result<string | undefined>(tx.objectStore(GRAPHS).get(id))]);
  let graph: SavedGraph | null = null;
  try { graph = text ? readGraph(JSON.parse(text))?.graph ?? null : null; } catch { graph = null; }
  if (!meta || !graph) return "That version could not be read.";
  const shared = (await openElsewhere())(meta.doc);
  // `load` saves the current graph first (see startVersionHistory).
  useGraph.getState().load({ ...graph, settings: { ...DEFAULT_SETTINGS, ...graph.settings },
    rows: graph.rows.map((r) => (r.kind === "expression" ? { ...r, playing: false } : r)) });
  // A graph another tab is editing keeps its history to itself; this copy starts its own.
  if (!shared) setDoc(meta.doc);
  // The loaded graph is normalised (playback off, merged settings), so its text differs from the stored one.
  lastSaved.set(currentDoc(), hashText(JSON.stringify(currentGraph())));
  dirty = false;
  return null;
}

/** Desktop only: the window is closing or the app quitting. Save, then let it go. */
export async function saveBeforeClose() {
  try { await saveVersion(); } finally { await invoke("finish_close"); }
}

/** Save versions while the graph is edited and before it is replaced. Returns a stop function. */
export function startVersionHistory() {
  if (typeof indexedDB === "undefined") return () => {};
  hold(currentDoc());
  lastAt = Date.now();
  // Open before it is needed: a page being closed has no time to.
  void open().catch(() => {});
  // A reload keeps the tab's graph, but a browser may drop the version written as the page went (Safari does).
  void saveVersion();
  let timer = 0;
  const leave = () => {
    window.clearTimeout(timer); timer = 0;
    if (dirty) void saveVersion(true);
    try { sessionStorage.removeItem(LIVE_KEY); } catch { /* storage blocked */ }
  };
  const save = () => { window.clearTimeout(timer); timer = 0; if (dirty) void saveVersion(); };
  const unsubscribe = useGraph.subscribe((s, prev) => {
    const viewEdited = s.view !== prev.view && s.view !== s.layoutView;
    if (s.rows === prev.rows && s.settings === prev.settings && s.title === prev.title && !viewEdited && s.mode === prev.mode && s.camera === prev.camera) return;
    dirty = true;
    if (!timer) timer = window.setTimeout(save, Math.max(0, lastAt + VERSION_INTERVAL_MS - Date.now()));
  });
  // Whatever replaces the graph is a new document with its own history.
  onBeforeReplace(() => {
    window.clearTimeout(timer); timer = 0;
    void saveVersion();
    setDoc(newDocId());
  });
  // Hidden rather than only unloading: a write started while the page unloads may never finish.
  const hidden = () => { if (document.visibilityState === "hidden") save(); };
  document.addEventListener("visibilitychange", hidden);
  const back = () => { try { sessionStorage.setItem(LIVE_KEY, "1"); } catch { /* storage blocked */ } };
  window.addEventListener("pagehide", leave);
  window.addEventListener("pageshow", back);
  if (isTauri()) {
    // Quitting from the Dock or at logout asks nobody, so leaving the app saves too.
    window.addEventListener("blur", save);
    // The host holds the window open for this, briefly (src-tauri/src/close.rs).
    void import("@tauri-apps/api/event").then(({ listen }) => listen("locus://closing", () => { void saveBeforeClose(); }));
  }
  return () => {
    unsubscribe(); onBeforeReplace(null); window.clearTimeout(timer);
    document.removeEventListener("visibilitychange", hidden);
    window.removeEventListener("pagehide", leave); window.removeEventListener("pageshow", back); window.removeEventListener("blur", save);
  };
}
