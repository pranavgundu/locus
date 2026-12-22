import { flushSync } from "react-dom";
import { MAX_PASTED_LINES, withCells, withLines } from "../../lib/block";
import { postNotice } from "../../lib/notice";
import { useGraph } from "../../state/store";
import type { ExpressionRow } from "../../state/model";
import { focusMathCell } from "../Cell";

/** Pasted lines: the first is in row `id` already, as `patch`; the rest become rows under it. One undo step. */
export function pasteLines(id: string, patch: Partial<ExpressionRow>, more: string[]) {
  const s = useGraph.getState();
  // The first line counts too. The rest are left out rather than half of them, and said to be.
  const fits = more.length < MAX_PASTED_LINES;
  if (!fits) postNotice(`Paste up to ${MAX_PASTED_LINES} lines at a time. Only the first line was pasted.`);
  let last = id;
  s.commit((st) => {
    const next = withLines(st.rows, id, patch, fits ? more : []);
    last = next.last;
    return { rows: next.rows };
  });
  if (last !== id) s.focusRow(last);
}

/** Pasted spreadsheet cells: a table in the empty row `id`, or under a row that holds something. One undo step. */
export function pasteCells(id: string, cells: string[][]) {
  try {
    const next = withCells(useGraph.getState().rows, id, cells);
    flushSync(() => useGraph.getState().commit(() => ({ rows: next.rows })));
    focusMathCell(document.querySelector<HTMLElement>(`[data-row="${next.table}"] [data-cell="0:0"]`));
  } catch (error) {
    postNotice(error instanceof Error ? error.message : String(error));
  }
}
