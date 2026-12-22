import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { MathInput, type MathInputHandle } from "../Input";
import { MathCell, focusMathCell, type CellMove } from "../Cell";
import { Check, cn, Icon, IconButton, Tip } from "../ui";
import { useGraph } from "../../state/store";
import { useScene } from "../../engine/scene";
import { buildDocument, isIdentifier, tableProblems } from "../../engine/document";
import { nextTableColumn, pasteNote, pasteTable } from "../../lib/table";
import { prettyError } from "../../lib/explain";
import type { SceneRow, Value } from "../../lib/types";
import { ColumnStyle } from "./Column";
import { Var } from "./Regression";
import { expression, type Row, type TableRow } from "../../state/model";
import { exportBlob } from "../../graph/exporter";
import { tableToCsv, tableToTsv, type CellValues } from "../../io/csv";

/** Past this many rows only the ones in view (plus a margin) are mounted; each cell is a math field,
 *  and 10,000 rows of them took ten seconds and 278,000 DOM nodes to open. */
export const VIRTUAL_FROM = 150;
const OVERSCAN = 12;
const SCROLL_HEIGHT = 420;
/** Problems spelled out under a table; the rest are counted. */
const LISTED = 3;

/** What the engine says about a table's columns, as text so that a new scene with the same problems re-renders nothing. */
function useColumnErrors(row: TableRow) {
  const text = useScene((s) => {
    const found = row.columns.flatMap((_, i) => {
      const id = `${row.id}#c${i}`, column = s.result?.rows.get(id);
      return column?.error || column?.cells?.length ? [[id, { error: column.error, cells: column.cells }]] : [];
    });
    return found.length ? JSON.stringify(found) : "";
  });
  return useMemo(() => new Map<string, SceneRow>(text ? JSON.parse(text) : []), [text]);
}

/** The number each cell came to, from the scene, while the scene is of the table as it stands. */
function cellValues(row: TableRow, decimalComma?: boolean): CellValues {
  const result = useScene.getState().result;
  const now = new Map(buildDocument([row], { decimalComma }).expressions.map((e) => [e.id, e.source]));
  return row.columns.map((_, i) => {
    const id = `${row.id}#c${i}`, value = result?.rows.get(id)?.value;
    if (value?.type !== "list" || result?.doc.expressions.find((e) => e.id === id)?.source !== now.get(id)) return undefined;
    return (value.value as Value[]).map((v) => (v.type === "number" && typeof v.value === "number" ? v.value : NaN));
  });
}

export function TableBody({ row }: { row: TableRow }) {
  const update = (columns: TableRow["columns"], coalesce?: string) => useGraph.getState().updateRow(row.id, { columns }, coalesce);
  const decimalComma = useGraph((s) => s.settings.decimalComma);
  const heads = useRef<(MathInputHandle | null)[]>([]);
  /** The cell being edited: it stays mounted when it scrolls away, and is not called wrong while half typed. */
  const [editing, setEditing] = useState<{ c: number; r: number } | null>(null);
  const errors = useColumnErrors(row);
  const problems = useMemo(() => tableProblems(row, errors, decimalComma), [row, errors, decimalComma]);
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
  // A new table takes the caret in its first cell, however it was added.
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => { if (focus) focusMathCell(table.current?.querySelector<HTMLElement>('[data-cell="0:0"]')); }, [focus]);
  // The rows to mount: those in view, and the one being edited. Runs of the others are one tall blank row each.
  const shown = Array.from({ length: Math.max(0, lastRow - firstRow) }, (_, k) => firstRow + k);
  if (virtual && editing && editing.r < rowsShown) {
    if (editing.r < firstRow) shown.unshift(editing.r);
    else if (editing.r >= lastRow) shown.push(editing.r);
  }
  const gap = (from: number, to: number) => virtual && to > from
    && <tr key={`gap${from}`} aria-hidden style={{ height: (to - from) * scroll.rowHeight }}><td colSpan={row.columns.length + 1} /></tr>;
  // Row height is measured from what is mounted, so taller rows (fractions) keep the spacers honest.
  useLayoutEffect(() => {
    if (!virtual) return;
    const mounted = table.current?.querySelectorAll<HTMLElement>("tbody tr[data-r]");
    if (!mounted?.length) return;
    const h = Array.from(mounted).reduce((n, tr) => n + tr.offsetHeight, 0) / mounted.length;
    if (h > 8 && Math.abs(h - scroll.rowHeight) > 0.5) setScroll((v) => ({ ...v, rowHeight: h }));
  });
  const setCell = (ci: number, ri: number, v: string, run: number) => {
    setPasteError(null);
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
      case "enter-up": case "up": if (ri > 0) move(ci, ri - 1); else heads.current[ci]?.focus(true); return true;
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
    try {
      const columns = pasteTable(row, ci, ri, text, useGraph.getState().rows, decimalComma);
      const note = pasteNote(columns, ci, text);
      // Headers that cannot name a column go into a note above, as they do for an imported file, in the same undo step.
      useGraph.getState().commit((s) => ({ rows: s.rows.flatMap((r) => r.id !== row.id ? [r] : [...(note ? [{ ...note, folder: r.folder }] : []), { ...r, columns } as Row]) }));
      setPasteError(null);
    }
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
  const patchColumn = (id: string) => (patch: Partial<TableRow["columns"][number]>, coalesce?: string) =>
    update(row.columns.map((x) => (x.id === id ? { ...x, ...patch } : x)), coalesce);
  const engineName = (latex: string) => latex.trim().replace(/[{}]/g, "");
  const label = (ci: number) => { const c = row.columns[ci]; return isIdentifier(c.latex) ? <Var name={engineName(c.latex)} /> : <>column {ci + 1}</>; };
  const wrong = [
    ...[...problems.headers].map(([ci, message]) => ({ key: `h${ci}`, where: <>Column {ci + 1}</>, message })),
    ...problems.cells.flatMap((cells, ci) => [...cells].filter(([ri]) => editing?.c !== ci || editing.r !== ri)
      .map(([ri, message]) => ({ key: `${ci}:${ri}`, where: <>Row {ri + 1} of {label(ci)}</>, message }))),
  ];
  const footButton = "rounded px-1 hover:bg-hover hover:text-text pointer-coarse:min-h-8";
  return (
    <div className="py-1.5">
      <div className="flex items-start gap-1">
      <div className="paper-scroll max-h-[420px] min-w-0 overflow-auto rounded-[5px] border border-rule [scroll-padding-top:34px]"
        onScroll={virtual ? (e) => {
          const top = e.currentTarget.scrollTop;
          setScroll((v) => Math.floor(top / v.rowHeight) === Math.floor(v.top / v.rowHeight) ? v : { ...v, top });
        } : undefined}>
        <table ref={table} className="border-collapse text-[1.0625rem]">
          <caption className="sr-only">Data table. Paste spreadsheet cells; use Tab, Enter, or arrow keys to navigate.</caption>
          {/* A border would scroll away from a sticky header, so its line is a shadow. */}
          <thead className="sticky top-0 z-10 shadow-[0_1px_0_var(--rule)]">
            <tr className="bg-chrome">
              <th className="bg-chrome" aria-label="Row number" />
              {row.columns.map((c, ci) => (
                <th key={c.id} className="group/col relative min-w-[84px] bg-chrome px-1.5 py-0.5 text-left font-normal [&:not(:first-child)]:border-l [&:not(:first-child)]:border-rule">
                  <div className="flex items-center gap-1.5">
                    {ci > 0 && <ColumnStyle column={c} name={engineName(c.latex) || `column ${ci + 1}`} onChange={patchColumn(c.id)} />}
                    <div className="min-w-[40px] flex-1">
                      <div className={cn("math-compact", problems.headers.has(ci) && "text-accent")}
                        // From a name, Down goes to the cells rather than into its subscript.
                        onKeyDownCapture={(e) => {
                          if (e.key !== "ArrowDown" || e.shiftKey || e.metaKey || e.altKey || e.currentTarget.querySelector("[data-completing]")) return;
                          e.preventDefault(); e.stopPropagation(); move(ci, 0);
                        }}>
                        <MathInput value={c.latex} placeholder="name" label={`Name of column ${ci + 1}`} invalid={problems.headers.has(ci)} handle={(h) => { heads.current[ci] = h; }}
                          onChange={(latex, run) => patchColumn(c.id)({ latex }, `head:${c.id}:${run}`)}
                          onEnter={() => move(ci, 0)}
                          onExit={(side, deleting) => { if (!deleting) heads.current[ci + (side === "right" ? 1 : -1)]?.focus(side === "right" ? "start" : true); }} />
                      </div>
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
          <tbody onFocus={(e) => {
            const at = (e.target as HTMLElement).closest<HTMLElement>("[data-cell]")?.dataset.cell?.split(":").map(Number);
            setEditing((old) => !at ? null : old?.c === at[0] && old.r === at[1] ? old : { c: at[0], r: at[1] });
          }} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setEditing(null); }}>
            {shown.flatMap((ri, k) => [gap(k ? shown[k - 1] + 1 : 0, ri), (
              <tr key={ri} data-r={ri} className="group/cellrow [&:not(:last-child)]:border-b [&:not(:last-child)]:border-rule-2">
                <td className="relative bg-chrome px-1.5 text-center text-[0.6875rem] text-muted"><span>{ri + 1}</span>
                  <button aria-label={`Delete data row ${ri + 1}`} title="Delete data row" className="table-remove-row absolute inset-0 bg-chrome opacity-0 hover:text-accent group-hover/cellrow:opacity-100 focus-visible:opacity-100"
                    onClick={() => update(row.columns.map(col => ({ ...col, values: col.values.filter((_, i) => i !== ri) })))}>×</button>
                </td>
                {row.columns.map((c, ci) => {
                  const problem = editing?.c === ci && editing.r === ri ? undefined : problems.cells[ci]?.get(ri);
                  return (
                  <td key={c.id} title={problem && prettyError(problem)} onMouseDown={(e) => { if (e.target === e.currentTarget) { e.preventDefault(); move(ci, ri); } }}
                    className={cn("cursor-text p-0 [&:not(:first-child)]:border-l [&:not(:first-child)]:border-rule-2 focus-within:bg-[color-mix(in_srgb,var(--highlight)_7%,var(--graph))]",
                      problem ? "bg-[color-mix(in_srgb,var(--accent)_12%,var(--graph))] shadow-[inset_0_0_0_1px_var(--accent)]" : "bg-graph")}>
                    {/* The color is the table cell's, so beside a tall fraction and under a wide header it leaves no bare strip. */}
                    <MathCell cell={`${ci}:${ri}`} value={c.values[ri] ?? ""} label={`Row ${ri + 1}, ${c.latex}`}
                      onChange={(latex, run) => setCell(ci, ri, latex, run)} onMove={(to) => cellMove(ci, ri, to)} onPaste={(text) => paste(ci, ri, text)}
                      invalid={!!problem} className="table-cell-math w-full min-w-[84px] px-1" />
                  </td>
                  );
                })}
              </tr>
            )])}
            {gap((shown.at(-1) ?? -1) + 1, rowsShown)}
          </tbody>
        </table>
      </div>
      <Tip label="Add column">
        <IconButton label="Add column" className="h-7 w-7" onClick={() => {
          update([...row.columns, nextTableColumn(row.columns, useGraph.getState().rows)]);
        }}><Icon name="plus" className="h-4 w-4" /></IconButton>
      </Tip>
      </div>
      {pasteError && <div role="alert" className="mt-1 text-[0.8125rem] italic text-accent">{pasteError}</div>}
      {wrong.length > 0 && <div data-table-problems aria-live="polite" className="mt-1 text-[0.8125rem] italic text-accent">
        {wrong.slice(0, LISTED).map((w) => <div key={w.key}>{w.where}: {prettyError(w.message)}</div>)}
        {wrong.length > LISTED && <div>and {(wrong.length - LISTED).toLocaleString()} more</div>}
      </div>}
      <div className="-ml-1 mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[0.8125rem] text-muted">
        {fitColumn && (
          <button aria-label="Add regression" title={`Adds ${fitColumn.latex} ~ below the table; type the model after it`}
            className={footButton} onClick={addRegression}>Add regression</button>
        )}
        <button aria-label="Copy table as TSV" title="Copy the table as tab-separated text, for a spreadsheet"
          className={footButton} onClick={() => { void navigator.clipboard.writeText(tableToTsv(row, cellValues(row, decimalComma))).catch(() => {}); }}>Copy</button>
        <button aria-label="Download table as CSV" title="Download the table as a CSV file"
          className={footButton} onClick={() => exportBlob(new Blob([tableToCsv(row, cellValues(row, decimalComma))], { type: "text/csv" }), "csv")}>CSV</button>
        <span className="ml-1 flex flex-wrap items-center gap-x-3 gap-y-0.5">
        <Check checked={!!row.drag} onChange={(drag) => useGraph.getState().updateRow(row.id, { drag })}>Drag points</Check>
        <Check checked={!row.hidden} onChange={(shown) => useGraph.getState().updateRow(row.id, { hidden: !shown })}>Plot table</Check>
        </span>
      </div>
    </div>
  );
}
