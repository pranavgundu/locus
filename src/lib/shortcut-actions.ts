/** What each app-wide shortcut in src/lib/shortcuts.ts does. */
import { useGraph, visibleRows } from "../state/store";
import { expression, fieldRowId, newId, nextInk, type Row } from "../state/model";
import { newTable } from "./table";
import { saveGraphFile } from "../io/graph-file";
import { setTheme } from "../state/theme";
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

/** The last row of a folder's block (its header or last member), or the row itself. */
function blockEnd(rows: Row[], row: Row): string {
  const folder = row.kind === "folder" ? row.id : undefined;
  if (!folder) return row.id;
  return rows.findLast((r) => r.id === folder || r.folder === folder)!.id;
}

/** New rows go after the current one; a folder goes after the whole folder it would land in. */
function add(make: (rows: Row[]) => Row) {
  const s = useGraph.getState();
  const row = make(s.rows);
  const at = current();
  let after: string | null = at?.id ?? null;
  if (at && row.kind === "folder") {
    const owner = at.kind === "folder" ? at : s.rows.find((r) => r.id === at.folder);
    after = owner ? blockEnd(s.rows, owner) : at.id;
  }
  s.insertRow(row, after);
  return row;
}

/** A copy with fresh ids. A regression's residuals row belongs to the original, so the copy
 *  starts without one. */
function copyRow(row: Row, folder?: string): Row {
  const id = newId();
  switch (row.kind) {
    case "table": return { ...row, id, folder, columns: row.columns.map((c) => ({ ...c, id: newId("c") })) };
    case "expression": return { ...row, id, folder, ...(row.regression && { regression: { ...row.regression, residualsRow: undefined } }), playing: false };
    default: return { ...row, id, ...(row.kind !== "folder" && { folder }) } as Row;
  }
}

function duplicate() {
  const s = useGraph.getState();
  const row = current();
  if (!row) return;
  const copies: Row[] = [];
  if (row.kind === "folder") {
    const header = copyRow(row);
    copies.push(header, ...s.rows.filter((r) => r.folder === row.id).map((r) => copyRow(r, header.id)));
  } else copies.push(copyRow(row, row.folder));
  const end = blockEnd(s.rows, row);
  s.commit((d) => {
    const rows = [...d.rows];
    rows.splice(rows.findIndex((r) => r.id === end) + 1, 0, ...copies);
    return { rows };
  });
  s.focusRow(copies[0].id);
}

/** Delete the current row and carry on in the one after it (or before, at the end). */
function remove() {
  const s = useGraph.getState();
  const row = current();
  if (!row) return;
  const shown = visibleRows(s.rows).filter((r) => r.id !== row.id && r.folder !== row.id);
  const i = visibleRows(s.rows).findIndex((r) => r.id === row.id);
  const next = shown[Math.min(i, shown.length - 1)];
  s.removeRows([row.id]);
  const after = useGraph.getState();
  const land = next && after.rows.some((r) => r.id === next.id) ? next.id : after.rows[0]?.id;
  if (land) after.focusRow(land);
}

/** Hide or show the selected rows (several, when the list has them) or the current one. */
function toggleHidden() {
  const s = useGraph.getState();
  const id = currentRowId();
  const ids = s.selection.length > 1 && (!id || s.selection.includes(id)) ? s.selection : id ? [id] : [];
  const rows = s.rows.filter((r) => ids.includes(r.id) && r.kind !== "note");
  if (!rows.length) return;
  // Mixed rows all hide; all-hidden rows all show.
  const hide = rows.some((r) => !("hidden" in r) || !r.hidden);
  s.commit((d) => ({ rows: d.rows.map((r) => (rows.some((x) => x.id === r.id) ? ({ ...r, hidden: hide } as Row) : r)) }));
}

/** Move the current row past its neighbour in the same folder, keeping the keyboard where it was. */
function move(dir: -1 | 1) {
  const s = useGraph.getState();
  const row = current();
  if (!row) return;
  const siblings = s.rows.filter((r) => r.folder === row.folder);
  const i = siblings.findIndex((r) => r.id === row.id);
  const focused = document.activeElement;
  if (dir < 0 && i > 0) s.moveRows([row.id], siblings[i - 1].id, row.folder);
  else if (dir > 0 && i + 1 < siblings.length) {
    const end = blockEnd(s.rows, siblings[i + 1]);
    const j = s.rows.findIndex((r) => r.id === end);
    s.moveRows([row.id], s.rows[j + 1]?.id ?? null, row.folder);
  } else return;
  // Moving a node in the DOM can drop its focus.
  requestAnimationFrame(() => {
    if (focused instanceof HTMLElement && focused.isConnected && document.activeElement !== focused) focused.focus();
  });
}

function setFolders(collapsed: boolean) {
  useGraph.getState().commit((s) => ({ rows: s.rows.map((r) => (r.kind === "folder" && r.collapsed !== collapsed ? { ...r, collapsed } : r)) }));
}

function goToList() {
  const s = useGraph.getState();
  const id = currentRowId() ?? visibleRows(s.rows)[0]?.id;
  if (!id) return;
  s.focusRow(id);
  // Rows that have no editor to focus (tables, images) still take the keyboard at their gutter.
  requestAnimationFrame(() => {
    if (!document.activeElement?.closest(`[data-row="${CSS.escape(id)}"]`)) {
      document.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"] .expression-gutter`)?.focus();
    }
  });
}

/** Flip what is on screen, whether it came from the setting or the system. */
function toggleTheme() {
  const set = document.documentElement.dataset.theme;
  const dark = set ? set === "dark" : window.matchMedia("(prefers-color-scheme: dark)").matches;
  setTheme(dark ? "light" : "dark");
}

/** Run a shortcut's action; false when it does not apply here (so the key does its usual thing). */
export function runShortcut(id: string): boolean {
  const s = useGraph.getState();
  switch (id) {
    case "undo": s.undo(); return true;
    case "redo": s.redo(); return true;
    case "save": saveGraphFile(); return true;
    case "keypad": s.toggleKeypad(); return true;
    case "mode": s.setMode(s.mode === "2d" ? "3d" : "2d"); return true;
    case "angle": s.setSettings({ angleMode: s.settings.angleMode === "degrees" ? "radians" : "degrees" }); return true;
    case "theme": toggleTheme(); return true;
    case "list": goToList(); return true;
    case "add-expression": add((rows) => expression("", nextInk(rows))); return true;
    case "add-note": add(() => ({ id: newId(), kind: "note", text: "" })); return true;
    case "add-folder": add(() => ({ id: newId(), kind: "folder", title: "Folder", collapsed: false, hidden: false })); return true;
    case "add-table": add((rows) => newTable(rows)); return true;
    case "duplicate": duplicate(); return true;
    case "delete": remove(); return true;
    case "hide": toggleHidden(); return true;
    // A focused graph keeps Alt+arrows for itself (the 3D cube turns).
    case "move-up": case "move-down":
      if (document.activeElement?.closest("[data-plot]")) return false;
      move(id === "move-up" ? -1 : 1);
      return true;
    case "collapse-all": setFolders(true); return true;
    case "expand-all": setFolders(false); return true;
    case "select-all": useGraph.setState({ selection: visibleRows(s.rows).map((r) => r.id) }); return true;
    case "remove-selected":
      if (!s.selection.length) return false;
      s.removeRows(s.selection);
      return true;
    case "deselect":
      if (!s.selection.length) return false;
      s.clearSelection();
      return true;
    // The rest need a mounted component: a dialog, a popover, the graph.
    default: return runCommand(id);
  }
}
