import { useGraph, visibleRows } from "../../state/store";
import { revealExpressionEditor } from "../mobile";

const elementOf = (id: string) => document.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"]`);

/** Neighbouring rows the caret can enter, for Enter / arrows / Backspace on empty. Tables and images are passed
 *  over: the arrows inside them move between their own fields, so they would not lead out again. */
export function neighbour(id: string, dir: -1 | 1) {
  const rows = visibleRows(useGraph.getState().rows).filter((r) => r.id === id || (r.kind !== "table" && r.kind !== "image"));
  const i = rows.findIndex((r) => r.id === id);
  return rows[i + dir]?.id;
}

/** ↑ or ↓ out of a row: down enters the next one at its start, up the previous one at its end. */
export function leaveRow(id: string, dir: -1 | 1) {
  const next = neighbour(id, dir);
  if (next) useGraph.getState().focusRow(next, dir === -1);
}

/** Backspace in an empty row: it goes, and the caret moves to the row before it (or after, at the top). The only
 *  row of a graph stays when it is an expression, and gives way to one when it is not. */
export function removeEmptyRow(id: string) {
  const s = useGraph.getState(), shown = visibleRows(s.rows), at = shown.findIndex((r) => r.id === id);
  if (s.rows.length === 1 && s.rows[0].kind === "expression") return;
  const next = neighbour(id, -1) ?? neighbour(id, 1) ?? (shown[at - 1] ?? shown[at + 1])?.id;
  s.removeRows([id]);
  s.focusRow(next ?? useGraph.getState().rows[0].id);
}

/** Scroll the list just enough to show a row; one taller than the list shows the part being edited, or its top. */
export function revealRow(id: string) {
  const row = elementOf(id), list = row?.closest<HTMLElement>(".expression-scroll");
  if (!row || !list?.clientHeight) return;
  const active = document.activeElement;
  if (row.offsetHeight <= list.clientHeight) revealExpressionEditor(row);
  else if (active instanceof HTMLElement && row.contains(active)) revealExpressionEditor(active.closest<HTMLElement>("[data-math-editor]") ?? active);
  else row.scrollIntoView({ block: "start" });
}
