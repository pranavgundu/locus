import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { MathInput } from "../Input";
import { MathCell, focusMathCell, type CellMove } from "../Cell";
import { Check, Icon, IconButton, Tip } from "../ui";
import { useGraph } from "../../state/store";
import { isIdentifier } from "../../engine/document";
import { nextTableColumn, pasteTable } from "../../lib/table";
import { css } from "../../graph/colors";
import { expression, type TableRow } from "../../state/model";
import { exportBlob } from "../../graph/exporter";
import { tableToCsv, tableToTsv } from "../../io/csv";

/** Past this many rows only the ones in view (plus a margin) are mounted; each cell is a math field,
 *  and 10,000 rows of them took ten seconds and 278,000 DOM nodes to open. */
export const VIRTUAL_FROM = 150;
const OVERSCAN = 12;
const SCROLL_HEIGHT = 420;

export function TableBody({ row }: { row: TableRow }) {
  const update = (columns: TableRow["columns"], coalesce?: string) => useGraph.getState().updateRow(row.id, { columns }, coalesce);
  const table = useRef<HTMLTableElement>(null);
  const [scroll, setScroll] = useState({ top: 0, rowHeight: 31 });
  const [pasteError, setPasteError] = useState<string | null>(null);
  const height = Math.max(2, ...row.columns.map((c) => c.values.length));
  // Always one empty row at the bottom to type into.
  const lastFilled = row.columns.some((c) => (c.values[height - 1] ?? "").trim() !== "");
  const rowsShown = lastFilled ? height + 1 : height;
  const virtual = rowsShown > VIRTUAL_FROM;
  const firstRow = virtual ? Math.max(0, Math.floor(scroll.top / scroll.rowHeight) - OVERSCAN) : 0;
  const lastRow = virtual ? Math.min(rowsShown, Math.ceil((scroll.top + SCROLL_HEIGHT) / scroll.rowHeight) + OVERSCAN) : rowsShown;
  // Row height is measured from what is mounted, so taller rows (fractions) keep the spacers honest.
  useLayoutEffect(() => {
    if (!virtual) return;
    const mounted = table.current?.querySelectorAll<HTMLElement>("tbody tr[data-r]");
    if (!mounted?.length) return;
    const h = Array.from(mounted).reduce((n, tr) => n + tr.offsetHeight, 0) / mounted.length;
    if (h > 8 && Math.abs(h - scroll.rowHeight) > 0.5) setScroll((v) => ({ ...v, rowHeight: h }));
  });
  const setCell = (ci: number, ri: number, v: string, run: number) => {
    update(row.columns.map((c, i) => {
      if (i !== ci) return c;
      const values = [...c.values];
      while (values.length <= ri) values.push("");
      values[ri] = v;
      return { ...c, values };
    }), `cell:${row.id}:${ci}:${ri}:${run}`);
  };
  const move = (c: number, r: number, at: "start" | "end" = "end") => {
    if (r < 0 || c < 0 || c >= row.columns.length) return;
    if (r >= rowsShown) update(row.columns.map(col => ({ ...col, values: Array.from({ length: r + 1 }, (_, i) => col.values[i] ?? "") })));
    // A row outside the mounted window is scrolled to first; the cell exists a frame or two later.
    const scroller = table.current?.parentElement;
    if (virtual && scroller && (r < firstRow || r >= lastRow)) {
      scroller.scrollTop = Math.max(0, r * scroll.rowHeight - SCROLL_HEIGHT / 2);
      setScroll((v) => ({ ...v, top: scroller.scrollTop }));
    }
    let tries = 0;
    const focus = () => {
      const cell = table.current?.querySelector<HTMLElement>(`[data-cell="${c}:${r}"]`);
      if (cell || ++tries > 6) focusMathCell(cell, at); else requestAnimationFrame(focus);
    };
    requestAnimationFrame(focus);
  };
  const cellMove = (ci: number, ri: number, to: CellMove): boolean => {
    const width = row.columns.length;
    switch (to) {
      case "enter": case "down": move(ci, ri + 1); return true;
      case "enter-up": case "up": move(ci, ri - 1); return true;
      case "left": if (ci > 0) move(ci - 1, ri); return true;
      case "right": if (ci < width - 1) move(ci + 1, ri, "start"); return true;
      case "previous":
        // Shift+Tab from the first cell of the first row leaves the table.
        if (ci > 0) move(ci - 1, ri);
        else if (ri > 0) move(width - 1, ri - 1);
        else return false;
        return true;
      case "next":
        if (ci < width - 1) move(ci + 1, ri);
        // Tab leaves the final cell instead of growing a row the user never meant to add.
        else if (ri + 1 < rowsShown) move(0, ri + 1);
        else return false;
        return true;
    }
  };
  const paste = (ci: number, ri: number, text: string) => {
    try { update(pasteTable(row, ci, ri, text, useGraph.getState().rows)); setPasteError(null); }
    catch (error) { setPasteError(error instanceof Error ? error.message : String(error)); }
    return true;
  };
  const removeColumn = (id: string) => update(row.columns.filter((c) => c.id !== id));
  // A regression is written by hand: `y_1 ~` goes in below the table, ready for any model.
  const fitColumn = isIdentifier(row.columns[0]?.latex ?? "") ? row.columns.slice(1).find((c) => isIdentifier(c.latex)) : undefined;
  const addRegression = () => {
    if (!fitColumn) return;
    const s = useGraph.getState();
    s.insertRow(expression(`${fitColumn.latex}\\sim `, fitColumn.color, { folder: row.folder }), row.id);
  };
  return (
    <div className="py-1.5">
      <div className="flex items-start gap-1">
      <div className="paper-scroll max-h-[420px] min-w-0 overflow-auto rounded-[5px] border border-rule"
        onScroll={virtual ? (e) => {
          const top = e.currentTarget.scrollTop;
          setScroll((v) => Math.floor(top / v.rowHeight) === Math.floor(v.top / v.rowHeight) ? v : { ...v, top });
        } : undefined}>
        <table ref={table} className="border-collapse text-[17px]">
          <caption className="sr-only">Data table. Paste spreadsheet cells; use Tab, Enter, or arrow keys to navigate.</caption>
          <thead>
            <tr className="bg-chrome">
              <th className="border-b border-rule" aria-label="Row number" />
              {row.columns.map((c, ci) => (
                <th key={c.id} className="group/col relative min-w-[84px] border-b border-rule px-1.5 py-0.5 text-left font-normal [&:not(:first-child)]:border-l [&:not(:first-child)]:border-rule">
                  <div className="flex items-center gap-1.5">
                    {ci > 0 && (
                      <button aria-label={c.hidden ? "Show points" : "Hide points"} title={c.hidden ? "Show points" : "Hide points"}
                        className="h-2.5 w-2.5 shrink-0 rounded-full"
                        style={{ background: c.hidden ? "transparent" : css(c.color), boxShadow: `inset 0 0 0 1.5px ${css(c.color)}` }}
                        onClick={() => update(row.columns.map((x) => (x.id === c.id ? { ...x, hidden: !x.hidden } : x)))} />
                    )}
                    <div className="min-w-[40px] flex-1">
                      <MathInputCompact value={c.latex} onChange={(latex, run) => update(row.columns.map((x) => (x.id === c.id ? { ...x, latex } : x)), `head:${c.id}:${run}`)} />
                    </div>
                    {ci > 0 && row.columns.length > 2 && (
                      <button aria-label="Remove column" title="Remove column" onClick={() => removeColumn(c.id)}
                        className="table-remove-column grid h-5 w-5 place-items-center rounded text-muted opacity-0 hover:bg-hover hover:text-text group-hover/col:opacity-100 focus-visible:opacity-100">
                        <Icon name="close" className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {virtual && firstRow > 0 && <tr aria-hidden style={{ height: firstRow * scroll.rowHeight }}><td colSpan={row.columns.length + 1} /></tr>}
            {Array.from({ length: lastRow - firstRow }, (_, k) => firstRow + k).map((ri) => (
              <tr key={ri} data-r={ri} className="group/cellrow [&:not(:last-child)]:border-b [&:not(:last-child)]:border-rule-2">
                <td className="relative bg-chrome px-1.5 text-center text-[11px] text-muted"><span>{ri + 1}</span>
                  <button aria-label={`Delete data row ${ri + 1}`} title="Delete data row" className="table-remove-row absolute inset-0 bg-chrome opacity-0 hover:text-accent group-hover/cellrow:opacity-100 focus-visible:opacity-100"
                    onClick={() => update(row.columns.map(col => ({ ...col, values: col.values.filter((_, i) => i !== ri) })))}>×</button>
                </td>
                {row.columns.map((c, ci) => (
                  <td key={c.id} className="p-0 [&:not(:first-child)]:border-l [&:not(:first-child)]:border-rule-2">
                    {/* The cell fills its column, so a wide header leaves no bare strip beside it. */}
                    <MathCell cell={`${ci}:${ri}`} value={c.values[ri] ?? ""} label={`Row ${ri + 1}, ${c.latex}`}
                      onChange={(latex, run) => setCell(ci, ri, latex, run)} onMove={(to) => cellMove(ci, ri, to)} onPaste={(text) => paste(ci, ri, text)}
                      className="table-cell-math w-full min-w-[84px] bg-graph px-1 focus-within:bg-[color-mix(in_srgb,var(--highlight)_7%,var(--graph))]" />
                  </td>
                ))}
              </tr>
            ))}
            {virtual && lastRow < rowsShown && <tr aria-hidden style={{ height: (rowsShown - lastRow) * scroll.rowHeight }}><td colSpan={row.columns.length + 1} /></tr>}
          </tbody>
        </table>
      </div>
      <Tip label="Add column">
        <IconButton label="Add column" className="h-7 w-7" onClick={() => {
          update([...row.columns, nextTableColumn(row.columns, useGraph.getState().rows)]);
        }}><Icon name="plus" className="h-4 w-4" /></IconButton>
      </Tip>
      </div>
      {pasteError && <div role="alert" className="mt-1 text-[13px] text-accent">{pasteError}</div>}
      <div className="mt-1 flex flex-wrap items-center gap-3 text-[13px] text-muted">
        {fitColumn && (
          <button aria-label="Add regression" title={`Adds ${fitColumn.latex} ~ below the table; type the model after it`}
            className="rounded px-1 hover:bg-hover hover:text-text" onClick={addRegression}>Add regression</button>
        )}
        <button aria-label="Copy table as TSV" title="Copy the table as tab-separated text, for a spreadsheet"
          className="rounded px-1 hover:bg-hover hover:text-text" onClick={() => { void navigator.clipboard.writeText(tableToTsv(row)).catch(() => {}); }}>Copy</button>
        <button aria-label="Download table as CSV" title="Download the table as a CSV file"
          className="rounded px-1 hover:bg-hover hover:text-text" onClick={() => exportBlob(new Blob([tableToCsv(row)], { type: "text/csv" }), "csv")}>CSV</button>
        <Check checked={!!row.drag} onChange={(drag) => useGraph.getState().updateRow(row.id, { drag })}>Drag points</Check>
        <Check checked={!row.hidden} onChange={(shown) => useGraph.getState().updateRow(row.id, { hidden: !shown })}>Plot table</Check>
      </div>
    </div>
  );
}

function MathInputCompact({ value, onChange }: { value: string; onChange: (v: string, run: number) => void }): ReactNode {
  return <div className="math-compact"><MathInput value={value} onChange={onChange} /></div>;
}
