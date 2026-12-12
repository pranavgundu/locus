import { create } from "zustand";
import {
  DEFAULT_CAMERA, DEFAULT_SETTINGS, DEFAULT_VIEW, containAspect, expression, fieldRowId, nextInk, squareUnits, validView,
  type Camera3D, type GraphSettings, type Row, type View2D,
} from "./model";

type Snapshot = { title: string; rows: Row[]; settings: GraphSettings; view?: View2D; mode?: Mode; camera?: Camera3D };
type Mode = "2d" | "3d";

type GraphState = Snapshot & {
  view: View2D;
  mode: Mode;
  camera: Camera3D;
  /** The graph paper in CSS pixels; rows read it as `width` and `height`, as in Desmos. */
  graphSize: { width: number; height: number };
  selection: string[];
  /** Row the caret should move into; `seq` re-triggers focusing the same row. */
  focus: { id: string; atEnd: boolean; seq: number } | null;
  /** Row whose editor currently has focus; the keypad types into it. */
  active: string | null;
  keypad: boolean;
  /** The ticker is playing. Not saved: a reopened graph starts paused, as in Desmos. */
  tickerRunning: boolean;
  /** Why the ticker last stopped by itself. */
  tickerError: string | null;
  past: Snapshot[];
  future: Snapshot[];
  lastEdit: { key: string; at: number } | null;
  /** Outcome of the latest autosave write; a failed quota write stays visible until a retry succeeds. */
  saveState: { status: "idle" | "error"; message: string | null };

  /** Every undoable change goes through here. Same `coalesce` key within 600 ms merges into one step. */
  commit: (change: (s: Snapshot) => Partial<Snapshot>, coalesce?: string) => void;
  updateRow: (id: string, patch: Partial<Row>, coalesce?: string) => void;
  insertRow: (row: Row, after?: string | null, focus?: boolean) => void;
  /** Swap a row for another in place (one undo step), keeping its folder. */
  replaceRow: (id: string, row: Row) => void;
  removeRows: (ids: string[]) => void;
  moveRows: (ids: string[], before: string | null, folder?: string) => void;
  setSettings: (patch: Partial<GraphSettings>) => void;
  setTitle: (title: string) => void;
  setView: (view: View2D) => void;
  /** The most recent automatic aspect fit; not a document edit on its own. */
  layoutView?: View2D;
  setLayoutView: (view: View2D) => void;
  setMode: (mode: Mode) => void;
  setCamera: (camera: Camera3D) => void;
  setGraphSize: (width: number, height: number) => void;
  select: (id: string, extend: "replace" | "toggle" | "range") => void;
  clearSelection: () => void;
  focusRow: (id: string, atEnd?: boolean) => void;
  setActive: (id: string | null) => void;
  toggleKeypad: () => void;
  load: (doc: Snapshot) => void;
  /** Start over: blank expressions, default title, settings, view, mode and camera, in one undo step. */
  clearAll: () => void;
  undo: () => void;
  redo: () => void;
};

const COALESCE_MS = 600;
const HISTORY_LIMIT = 200;
const snapshot = (s: Snapshot, changed: Partial<Snapshot>): Snapshot => ({
  title: s.title, rows: s.rows, settings: s.settings,
  ...(changed.view && { view: s.view }),
  ...(changed.mode && { mode: s.mode }),
  ...(changed.camera && { camera: s.camera }),
});
/** Document edits may remove the row that owned the selection or editor. */
function liveUI(s: GraphState, rows: Row[]) {
  const live = new Set(visibleRows(rows).map(r => r.id));
  return {
    selection: s.selection.filter(id => live.has(id)),
    focus: s.focus && live.has(s.focus.id) ? s.focus : null,
    active: s.active && live.has(fieldRowId(s.active)) ? s.active : null,
  };
}

const starter = (): Row[] => [expression("", "prussian")];

/** Called just before a whole new document replaces the current one (version history keeps it). */
let beforeReplace: (() => void) | null = null;
export function onBeforeReplace(callback: (() => void) | null) { beforeReplace = callback; }
/** For paths that replace the document without `load` (opening a file). */
export function replacingDocument() { beforeReplace?.(); }
export const DEFAULT_TITLE = "Untitled graph";

export const useGraph = create<GraphState>()((set, get) => ({
  title: DEFAULT_TITLE,
  rows: starter(),
  settings: DEFAULT_SETTINGS,
  view: DEFAULT_VIEW,
  mode: "2d",
  camera: DEFAULT_CAMERA,
  graphSize: { width: 0, height: 0 },
  selection: [],
  focus: null,
  active: null,
  keypad: false,
  tickerRunning: false,
  tickerError: null,
  past: [],
  future: [],
  lastEdit: null,
  saveState: { status: "idle", message: null },

  commit(change, coalesce) {
    const s = get(), now = performance.now();
    const merge = coalesce !== undefined && s.lastEdit?.key === coalesce && now - s.lastEdit.at < COALESCE_MS;
    const next = change(s);
    if (next.view && !validView(next.view)) return;
    if (next.rows?.length === s.rows.length && next.rows.every((row, i) => row === s.rows[i])) next.rows = s.rows;
    if (next.settings && Object.entries(next.settings).every(([key, value]) => s.settings[key as keyof GraphSettings] === value)) next.settings = s.settings;
    if (Object.entries(next).every(([key, value]) => s[key as keyof GraphState] === value)) return;
    set({
      ...next,
      ...liveUI(s, next.rows ?? s.rows),
      past: merge ? s.past : [...s.past, snapshot(s, next)].slice(-HISTORY_LIMIT),
      future: [],
      lastEdit: coalesce === undefined ? null : { key: coalesce, at: now },
    });
  },
  updateRow(id, patch, coalesce) {
    get().commit((s) => ({ rows: s.rows.map((r) => (r.id === id && Object.entries(patch).some(([key, value]) => (r as unknown as Record<string, unknown>)[key] !== value) ? ({ ...r, ...patch } as Row) : r)) }), coalesce);
  },
  insertRow(row, after = null, focus = true) {
    get().commit((s) => {
      const rows = [...s.rows];
      const index = after === null ? -1 : rows.findIndex((r) => r.id === after);
      const at = index < 0 ? rows.length : index + 1;
      const anchor = after === null ? undefined : rows.find((r) => r.id === after);
      // A row added after a folder header or a folder member joins that folder.
      const folder = anchor?.kind === "folder" ? anchor.id : anchor?.folder;
      rows.splice(at, 0, row.kind === "folder" ? row : { ...row, folder: row.folder ?? folder });
      return { rows };
    });
    if (focus) get().focusRow(row.id);
  },
  replaceRow(id, row) {
    if (!get().rows.some(r => r.id === id)) return;
    const wasSelected = get().selection.includes(id);
    get().commit((s) => ({ rows: s.rows.map((r) => (r.id === id ? (row.kind === "folder" ? row : { ...row, folder: r.folder }) : r)) }));
    if (wasSelected && id !== row.id && visibleRows(get().rows).some(r => r.id === row.id)) {
      set((s) => ({ selection: [...new Set([...s.selection, row.id])] }));
    }
    get().focusRow(row.id);
  },
  removeRows(ids) {
    const drop = new Set(ids);
    get().commit((s) => {
      // Deleting a folder deletes its contents too, as in Desmos.
      for (const r of s.rows) if (r.folder && drop.has(r.folder)) drop.add(r.id);
      // A regression's plotted residuals have no meaning without it.
      for (const r of s.rows) if (drop.has(r.id) && r.kind === "expression" && r.regression?.residualsRow) drop.add(r.regression.residualsRow);
      let rows = s.rows.filter((r) => !drop.has(r.id));
      if (!rows.length) rows = [expression("", nextInk([]))];
      return { rows };
    });
    set((s) => ({ selection: s.selection.filter((id) => !drop.has(id)) }));
  },
  moveRows(ids, before, folder) {
    get().commit((s) => {
      const moving = new Set(ids);
      for (const r of s.rows) if (r.folder && moving.has(r.folder)) moving.add(r.id);
      if (before !== null && moving.has(before)) return {};
      const picked = s.rows.filter((r) => moving.has(r.id))
        .map((r) => (ids.includes(r.id) && r.kind !== "folder" && !(r.folder && moving.has(r.folder)) && r.folder !== folder ? ({ ...r, folder } as Row) : r));
      const rest = s.rows.filter((r) => !moving.has(r.id));
      const index = before === null ? -1 : rest.findIndex((r) => r.id === before);
      const at = index < 0 ? rest.length : index;
      rest.splice(at, 0, ...picked);
      return { rows: rest };
    });
  },
  setSettings(patch) {
    get().commit((s) => ({ settings: { ...s.settings, ...patch } }));
  },
  setTitle(title) {
    get().commit(() => ({ title }), "title");
  },
  setView: (view) => { if (validView(view)) set({ view, layoutView: undefined }); },
  setLayoutView: (view) => { if (validView(view)) set({ view, layoutView: view }); },
  setMode: (mode) => set({ mode }),
  setCamera: (camera) => set({ camera }),
  setGraphSize: (width, height) => {
    const size = { width: Math.round(width * 10) / 10, height: Math.round(height * 10) / 10 };
    const old = get().graphSize;
    if (size.width && size.height && (size.width !== old.width || size.height !== old.height)) set({ graphSize: size });
  },
  select(id, extend) {
    const { selection, rows } = get();
    const order = visibleRows(rows).map(r => r.id);
    if (!order.includes(id)) return;
    if (extend === "replace") return set({ selection: [id] });
    if (extend === "toggle") return set({ selection: selection.includes(id) ? selection.filter((x) => x !== id) : [...selection, id] });
    const anchor = selection.length ? order.indexOf(selection[selection.length - 1]) : order.indexOf(id);
    const [a, b] = [anchor, order.indexOf(id)].sort((x, y) => x - y);
    set({ selection: [...new Set([...selection, ...order.slice(a, b + 1)])] });
  },
  clearSelection: () => set({ selection: [] }),
  focusRow: (id, atEnd = true) => set((s) => ({ focus: { id, atEnd, seq: (s.focus?.seq ?? 0) + 1 } })),
  setActive: (active) => set({ active }),
  toggleKeypad: () => set((s) => ({ keypad: !s.keypad })),
  load(doc) {
    beforeReplace?.();
    set({ tickerRunning: false, tickerError: null });
    // A view saved on another screen keeps all of its box in sight; with square
    // axes the shorter side grows so circles stay round.
    const { width, height } = get().graphSize;
    const view = doc.view && squareUnits(doc.settings) ? containAspect(doc.view, width, height) : doc.view;
    get().commit(() => ({ title: doc.title, rows: doc.rows.length ? doc.rows : starter(), settings: doc.settings, view: view ?? DEFAULT_VIEW, mode: doc.mode ?? "2d", camera: doc.camera ?? DEFAULT_CAMERA }));
  },
  clearAll() {
    beforeReplace?.();
    set({ tickerRunning: false, tickerError: null, layoutView: undefined });
    get().commit(() => ({ title: DEFAULT_TITLE, rows: starter(), settings: DEFAULT_SETTINGS, view: DEFAULT_VIEW, mode: "2d", camera: DEFAULT_CAMERA }));
  },
  undo() {
    const s = get();
    const prev = s.past[s.past.length - 1];
    if (!prev) return;
    set({ ...prev, ...liveUI(s, prev.rows), past: s.past.slice(0, -1), future: [snapshot(s, prev), ...s.future], lastEdit: null });
  },
  redo() {
    const s = get();
    const next = s.future[0];
    if (!next) return;
    set({ ...next, ...liveUI(s, next.rows), past: [...s.past, snapshot(s, next)].slice(-HISTORY_LIMIT), future: s.future.slice(1), lastEdit: null });
  },
}));

/** Rows visible in the list: members of collapsed folders are skipped. */
export function visibleRows(rows: Row[]): Row[] {
  const collapsed = new Set(rows.filter((r) => r.kind === "folder" && r.collapsed).map((r) => r.id));
  return rows.filter((r) => !r.folder || !collapsed.has(r.folder));
}
