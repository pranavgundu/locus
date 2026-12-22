/** What each app-wide shortcut in src/lib/shortcuts.ts does. */
import { flushSync } from "react-dom";
import { useGraph, visibleRows } from "../state/store";
import { blockEnd, expression, fieldRowId, newId, nextInk, subtreeIds, type Row } from "../state/model";
import { placeInside, placeOutside, shiftRows, topRows } from "../state/order";
import { newTable } from "./table";
import { saveGraphFile } from "../io/files";
import { setTheme } from "../state/theme";
import { isPresenting, setPresenting, togglePresenting } from "../state/present";
import { usesTouchKeypad } from "../components/mobile";
import { revealRow } from "../components/expressions/navigation";
import { runCommand } from "./shortcuts";

/** The row the keyboard is in: the focused row in the list, else the expression being edited,
 *  else the last row selected. */
export function currentRowId(): string | undefined {
  const s = useGraph.getState();
  const focused = document.activeElement instanceof HTMLElement ? document.activeElement.closest<HTMLElement>("[data-row]")?.dataset.row : undefined;
  const id = focused ?? (s.active ? fieldRowId(s.active) : s.selection.at(-1));
  return id && s.rows.some((r) => r.id === id) ? id : undefined;
}

const rowsNow = () => useGraph.getState().rows;
const current = () => { const id = currentRowId(); return id ? rowsNow().find((r) => r.id === id) : undefined; };

/** The rows a shortcut acts on: every selected row when the current one is among several, else the current one. */
function currentIds(): string[] {
  const { selection } = useGraph.getState(), id = currentRowId();
  return !id ? [] : selection.length > 1 && selection.includes(id) ? selection : [id];
}
const gutterOf = (id: string) => document.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"] .expression-gutter`);

/** New rows, folders included, go after the current one and into its folder. */
function add(make: (rows: Row[]) => Row) {
  const s = useGraph.getState();
  const row = make(s.rows);
  s.insertRow(row, current()?.id ?? null);
  return row;
}

/** A copy with fresh ids. A regression's residuals row belongs to the original, so the copy
 *  starts without one. */
function copyRow(row: Row, folder?: string): Row {
  const id = newId();
  switch (row.kind) {
    case "table": return { ...row, id, folder, columns: row.columns.map((c) => ({ ...c, id: newId("c") })) };
    case "expression": return { ...row, id, folder, ...(row.regression && { regression: { ...row.regression, residualsRow: undefined } }), playing: false };
    default: return { ...row, id, folder } as Row;
  }
}

function duplicate() {
  const s = useGraph.getState();
  const originals = topRows(s.rows, currentIds());
  if (!originals.length) return;
  // Folders are copied with everything inside them, nested folders getting new ids too.
  const blocks = originals.map((row) => {
    const inside = subtreeIds(s.rows, [row.id]), ids = new Map<string, string>();
    const copies = s.rows.filter((r) => inside.has(r.id)).map((r) => {
      const copy = copyRow(r, r.id === row.id ? row.folder : ids.get(r.folder!) ?? r.folder);
      ids.set(r.id, copy.id);
      return copy;
    });
    return { end: blockEnd(s.rows, row.id), copies };
  });
  // Rows of one folder are copied as a group after the last of them; otherwise each copy follows its original.
  const together = originals.every((r) => r.folder === originals[0].folder);
  const after = new Map(together ? [[blocks.at(-1)!.end, blocks.flatMap((b) => b.copies)]] : blocks.map((b) => [b.end, b.copies]));
  s.commit((d) => ({ rows: d.rows.flatMap((r) => [r, ...(after.get(r.id) ?? [])]) }));
  const copied = blocks.map((b) => b.copies[0].id);
  if (copied.length === 1) return s.focusRow(copied[0]);
  // The copies are selected in place of the originals, so the next key acts on them.
  flushSync(() => useGraph.setState({ selection: copied, chosen: true }));
  gutterOf(copied.at(-1)!)?.focus();
}

/** Delete rows and carry on in the one after them (or before, at the end): in its editor, or at its number
 *  when the rows were deleted from the list rather than while typing, where a second Backspace does no harm. */
export function removeRows(ids: string[], land: "editor" | "number") {
  const s = useGraph.getState();
  const gone = subtreeIds(s.rows, ids), shown = visibleRows(s.rows);
  const at = shown.findIndex((r) => gone.has(r.id));
  const rest = [...shown.slice(at + 1), ...shown.slice(0, Math.max(0, at)).reverse()].filter((r) => !gone.has(r.id));
  flushSync(() => s.removeRows(ids));
  const after = useGraph.getState();
  // Deleting a regression takes its residuals along, so the row to land in may be gone too.
  const next = rest.find((r) => after.rows.some((x) => x.id === r.id));
  // With nothing left there is a new empty row, ready to type in (on a phone that would raise the keypad).
  if (land === "editor" || (!next && !usesTouchKeypad())) after.focusRow((next ?? after.rows[0]).id);
  else gutterOf((next ?? after.rows[0]).id)?.focus();
}

/** Hide or show the selected rows (several, when the list has them) or the current one. */
function toggleHidden() {
  const s = useGraph.getState();
  const ids = currentIds();
  const rows = s.rows.filter((r) => ids.includes(r.id) && r.kind !== "note");
  if (!rows.length) return;
  // Mixed rows all hide; all-hidden rows all show.
  const hide = rows.some((r) => !("hidden" in r) || !r.hidden);
  s.commit((d) => ({ rows: d.rows.map((r) => (rows.some((x) => x.id === r.id) ? ({ ...r, hidden: hide } as Row) : r)) }));
}

/** Move the current rows and keep the keyboard where it was, with the row it is in still in sight. */
function relocate(change: () => void) {
  const id = currentRowId(), focused = document.activeElement, before = rowsNow();
  flushSync(change);
  if (!id || rowsNow() === before) return;
  // Moving a node in the DOM can drop its focus.
  if (focused instanceof HTMLElement && focused.isConnected && document.activeElement !== focused) focused.focus({ preventScroll: true });
  revealRow(id);
}

/** Past the neighbour in the same folder. */
const move = (dir: -1 | 1) => relocate(() => { const ids = currentIds(); useGraph.getState().commit((s) => ({ rows: shiftRows(s.rows, ids, dir) })); });

/** Into the folder next to the current rows, or out of the one they are in. */
const refolder = (place: typeof placeInside) => relocate(() => {
  const s = useGraph.getState(), found = place(s.rows, currentIds());
  if (found) s.moveRows(found.ids, found.to.before, found.to.folder, true);
});

function setFolders(collapsed: boolean) {
  useGraph.getState().commit((s) => ({ rows: s.rows.map((r) => (r.kind === "folder" && r.collapsed !== collapsed ? { ...r, collapsed } : r)) }));
}

function goToList() {
  const s = useGraph.getState();
  const id = currentRowId() ?? visibleRows(s.rows)[0]?.id;
  // The list puts the keyboard at the number of a row that has no editor of its own.
  if (id) s.focusRow(id);
}

/** Select every row, from the list, so Delete is about the rows. */
function selectAll() {
  useGraph.getState().selectAll();
  document.querySelector<HTMLElement>(".expression-scroll")?.focus({ preventScroll: true });
}

/** Delete rows chosen on purpose, and only from the list itself: its numbers, or the list after Select all.
 *  Anywhere else (a toolbar button, the graph, the page after a dialog closed) the key is not about the rows. */
function removeSelected() {
  const s = useGraph.getState();
  if (s.chosen && s.selection.length && document.activeElement?.matches(".expression-scroll, .expression-gutter")) removeRows(s.selection, "number");
}

/** Flip what is on screen, whether it came from the setting or the system. */
function toggleTheme() {
  const set = document.documentElement.dataset.theme;
  const dark = set ? set === "dark" : window.matchMedia("(prefers-color-scheme: dark)").matches;
  setTheme(dark ? "light" : "dark");
}

/** Undo or redo, keeping the caret in the list: a step that takes away the editor being typed in (a new
 *  row, a grid) would otherwise leave the keyboard with the page. */
function travel(step: () => void) {
  const editor = document.activeElement?.closest("[data-math-editor]");
  const id = editor?.closest<HTMLElement>("[data-row]")?.dataset.row;
  const before = useGraph.getState().rows.map((r) => r.id);
  flushSync(step);
  if (!id || editor!.isConnected) return;
  const rows = useGraph.getState().rows, at = before.indexOf(id);
  const editable = (row: string | undefined) => rows.some((r) => r.id === row && r.kind === "expression");
  const replacement = rows[at] && !before.includes(rows[at].id) ? rows[at].id : undefined;
  const next = [id, replacement, ...before.slice(0, at).reverse(), ...before.slice(at + 1)].find(editable);
  if (next) useGraph.getState().focusRow(next);
}

/** Run a shortcut's action; false when it does not apply here (so the key does its usual thing). */
export function runShortcut(id: string): boolean {
  const s = useGraph.getState();
  switch (id) {
    case "undo": travel(s.undo); return true;
    case "redo": travel(s.redo); return true;
    case "save": saveGraphFile(); return true;
    case "keypad": s.toggleKeypad(); return true;
    case "mode": s.setMode(s.mode === "2d" ? "3d" : "2d"); return true;
    case "angle": s.setSettings({ angleMode: s.settings.angleMode === "degrees" ? "radians" : "degrees" }); return true;
    case "theme": toggleTheme(); return true;
    case "present": togglePresenting(); return true;
    case "list": goToList(); return true;
    case "add-expression": add((rows) => expression("", nextInk(rows))); return true;
    case "add-note": add(() => ({ id: newId(), kind: "note", text: "" })); return true;
    case "add-folder": add(() => ({ id: newId(), kind: "folder", title: "Folder", collapsed: false, hidden: false })); return true;
    case "add-table": add((rows) => newTable(rows)); return true;
    case "duplicate": duplicate(); return true;
    case "delete": { const ids = currentIds(); if (ids.length) removeRows(ids, "editor"); return true; }
    case "hide": toggleHidden(); return true;
    // A focused graph keeps Alt+arrows for itself (the 3D cube turns).
    case "move-up": case "move-down":
      if (document.activeElement?.closest("[data-plot]")) return false;
      move(id === "move-up" ? -1 : 1);
      return true;
    case "move-in": refolder(placeInside); return true;
    case "move-out": refolder(placeOutside); return true;
    case "collapse-all": setFolders(true); return true;
    case "expand-all": setFolders(false); return true;
    case "select-all": selectAll(); return true;
    // Taken even when it deletes nothing: outside a text field, some browsers go back a page on Backspace.
    case "remove-selected": removeSelected(); return true;
    case "deselect":
      // Esc leaves presentation mode, where there is no list to deselect in.
      if (isPresenting()) { setPresenting(false); return true; }
      if (!s.selection.length) return false;
      s.clearSelection();
      return true;
    // The rest need a mounted component: a dialog, a popover, the graph.
    default: return runCommand(id);
  }
}
