import { useGraph, visibleRows } from "../../state/store";

/** Neighbouring editable rows, for Enter / arrows / Backspace on empty. */
export function neighbour(id: string, dir: -1 | 1) {
  const rows = visibleRows(useGraph.getState().rows).filter((r) => r.kind === "expression");
  const i = rows.findIndex((r) => r.id === id);
  return rows[i + dir]?.id;
}
