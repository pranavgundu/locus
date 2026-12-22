import { flushSync } from "react-dom";
import { useEffect, useRef, useState, type MutableRefObject, type RefObject } from "react";
import { MathCell, focusMathCell, type CellMove } from "../Cell";
import { fields } from "../fields";
import { num } from "../../lib/format";
import { resultFormat } from "../../lib/decimals";
import { readPaste } from "../../lib/table";
import { postNotice } from "../../lib/notice";
import { cn } from "../ui";
import { useGraph } from "../../state/store";
import { MAX_MATRIX_SIZE, afterField, expression, joinHalves, nextInk, resizeMatrix, type ExpressionRow } from "../../state/model";
import { neighbour } from "./navigation";

/** The row's typed matrix: a bracketed grid of cells, navigated like a table, resized by dragging its corner. */
export function MatrixEditor({ row, grab }: { row: ExpressionRow; grab: MutableRefObject<boolean> }) {
  const stored = row.matrix!;
  // While the corner is dragged the grid previews the new size; the row is written once on release, as one undo step.
  const [preview, setPreview] = useState<{ rows: number; cols: number } | null>(null);
  const m = preview ? resizeMatrix(stored, preview.rows, preview.cols) : stored;
  const grid = useRef<HTMLDivElement>(null);
  const cell = (i: number, j: number) => grid.current?.querySelector<HTMLElement>(`[data-cell="${i}:${j}"]`);
  const go = (i: number, j: number, at: "start" | "end" = "end") => focusMathCell(cell(i, j), at);
  useEffect(() => { if (grab.current) { grab.current = false; requestAnimationFrame(() => go(0, 0)); } }, []);
  const setCell = (i: number, j: number, text: string, run: number) => useGraph.getState().updateRow(row.id, {
    matrix: { ...m, cells: m.cells.map((r, a) => (a === i ? r.map((c, b) => (b === j ? text : c)) : r)) },
  }, `cell:${row.id}:${i}:${j}:${run}`);
  /** Spreadsheet cells fill the grid from this cell on, growing it as far as a matrix goes. */
  const paste = (i: number, j: number, text: string) => {
    // Rows typed as `1 2 3` have spaces where a spreadsheet has tabs.
    const grid = text.includes("\t") ? text : text.trim().replace(/[^\S\n]+/g, "\t");
    const { cells, names } = readPaste(grid, useGraph.getState().settings.decimalComma);
    const all = names ? [names, ...cells] : cells;
    const rows = i + all.length, cols = j + Math.max(...all.map((r) => r.length));
    const next = resizeMatrix(stored, Math.max(stored.rows, rows), Math.max(stored.cols, cols));
    all.forEach((r, a) => r.forEach((c, b) => { if (i + a < next.rows && j + b < next.cols) next.cells[i + a][j + b] = c; }));
    if (rows > MAX_MATRIX_SIZE || cols > MAX_MATRIX_SIZE) postNotice(`A matrix holds up to ${MAX_MATRIX_SIZE} rows and columns, so the rest was left out.`);
    useGraph.getState().updateRow(row.id, { matrix: next });
    return true;
  };
  const leave = (dir: -1 | 1) => { const id = neighbour(row.id, dir); if (id) useGraph.getState().focusRow(id, dir === -1); };
  const move = (i: number, j: number, to: CellMove): boolean => {
    const last = i === m.rows - 1;
    switch (to) {
      case "enter":
        if (!last) go(i + 1, j);
        else { const s = useGraph.getState(); s.insertRow(expression("", nextInk(s.rows)), row.id); }
        return true;
      case "enter-up": if (i > 0) go(i - 1, j); return true;
      case "down": if (!last) go(i + 1, j); else leave(1); return true;
      case "up": if (i > 0) go(i - 1, j); else leave(-1); return true;
      case "left":
        if (j > 0) go(i, j - 1);
        else if (i > 0) go(i - 1, m.cols - 1);
        else fields.get(row.id)?.focus(true);
        return true;
      case "right":
        if (j < m.cols - 1) go(i, j + 1, "start");
        else if (!last) go(i + 1, 0, "start");
        else fields.get(afterField(row.id))?.focus("start");
        return true;
      case "next": case "previous": {
        const n = i * m.cols + j + (to === "previous" ? -1 : 1);
        if (n < 0 || n >= m.rows * m.cols) return false;
        go(Math.floor(n / m.cols), n % m.cols);
        return true;
      }
    }
  };
  const deleteEmpty = (i: number, j: number) => {
    if (i === 0 && j === 0 && m.cells.every((r) => r.every((c) => c.trim() === ""))) {
      // Backspacing out of an untouched grid takes it away, joining what was either side of it.
      // The caret goes to the join, which only exists once the row's editor holds the joined expression.
      const [before, after] = joinHalves(row.latex, row.matrixAfter ?? "");
      // It waits for the cell's editor to finish the key, since this takes that editor away.
      queueMicrotask(() => {
        flushSync(() => useGraph.getState().updateRow(row.id, { latex: before + after, matrix: undefined, matrixAfter: undefined }));
        fields.get(row.id)?.focusAfter(before);
      });
    } else move(i, j, "left");
  };
  return (
    <div className="flex min-w-0 max-w-full items-end" data-matrix={row.id}>
    {/* A wide grid scrolls between its brackets. */}
    <div className="relative min-w-0 px-2.5 py-1" aria-label={`${m.rows} by ${m.cols} matrix`}>
        <span className="absolute inset-y-0 left-0 w-[6px] border-y border-l border-current" />
        <span className="absolute inset-y-0 right-0 w-[6px] border-y border-r border-current" />
        <div className="paper-scroll overflow-x-auto">
        <div ref={grid} role="grid" className="grid w-max gap-1" style={{ gridTemplateColumns: `repeat(${m.cols}, minmax(3rem, max-content))` }}>
          {m.cells.flatMap((r, i) => r.map((text, j) => (
            // Each cell is lightly shaded so the grid reads as separate entries, even when empty.
            <MathCell key={`${i}:${j}`} cell={`${i}:${j}`} label={`Row ${i + 1}, column ${j + 1}`} value={text}
              onChange={(latex, run) => setCell(i, j, latex, run)} onMove={(to) => move(i, j, to)} onDeleteEmpty={() => deleteEmpty(i, j)} onPaste={(text) => paste(i, j, text)}
              className="matrix-cell rounded-[4px] bg-[color-mix(in_srgb,var(--text)_7%,transparent)] hover:bg-[color-mix(in_srgb,var(--text)_11%,transparent)] focus-within:bg-graph focus-within:shadow-[inset_0_0_0_1px_var(--rule)]" />
          )))}
        </div>
      </div>
    </div>
    <MatrixCorner grid={grid} matrix={m} onPreview={setPreview}
      onResize={(rows, cols) => { setPreview(null); if (rows !== stored.rows || cols !== stored.cols) useGraph.getState().updateRow(row.id, { matrix: resizeMatrix(stored, rows, cols) }); }} />
    </div>
  );
}

const clampSize = (n: number) => Math.max(1, Math.min(MAX_MATRIX_SIZE, n));

/**
 * The grip at a matrix's bottom-right corner. Dragging it adds or removes a row
 * or column each time the pointer travels one cell's pitch (measured from the
 * grid, so it follows font size and zoom); arrow keys do the same one step at a time.
 */
function MatrixCorner({ grid, matrix, onPreview, onResize }: {
  grid: RefObject<HTMLDivElement | null>;
  matrix: { rows: number; cols: number };
  onPreview: (size: { rows: number; cols: number } | null) => void;
  onResize: (rows: number, cols: number) => void;
}) {
  const drag = useRef<{ x: number; y: number; rows: number; cols: number; dx: number; dy: number; size: { rows: number; cols: number } } | null>(null);
  const [dragging, setDragging] = useState(false);
  const end = (commit: boolean) => {
    const d = drag.current;
    drag.current = null;
    setDragging(false);
    if (!d) return;
    if (commit) onResize(d.size.rows, d.size.cols);
    else onPreview(null);
  };
  return (
    <div className="relative mb-[-3px] ml-px shrink-0 self-end">
      <button type="button" tabIndex={0}
        aria-label={`Resize matrix, ${matrix.rows} by ${matrix.cols}. Drag, or use the arrow keys`}
        title="Drag to resize"
        className={cn("flex h-4 w-4 pointer-coarse:h-9 pointer-coarse:w-9 pointer-coarse:p-1.5 cursor-nwse-resize touch-none items-end justify-end rounded-sm text-muted outline-none hover:text-text focus-visible:text-text focus-visible:ring-1 focus-visible:ring-rule", dragging ? "text-text" : "opacity-60 hover:opacity-100 focus-visible:opacity-100")}
        onPointerDown={(e) => {
          const box = grid.current?.getBoundingClientRect();
          if (e.button !== 0 || !box) return;
          e.preventDefault();
          e.stopPropagation();
          const style = getComputedStyle(grid.current!);
          const gapX = parseFloat(style.columnGap) || 0, gapY = parseFloat(style.rowGap) || 0;
          drag.current = {
            x: e.clientX, y: e.clientY, rows: matrix.rows, cols: matrix.cols,
            dx: (box.width + gapX) / matrix.cols, dy: (box.height + gapY) / matrix.rows,
            size: { rows: matrix.rows, cols: matrix.cols },
          };
          e.currentTarget.setPointerCapture(e.pointerId);
          setDragging(true);
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d) return;
          const size = { rows: clampSize(Math.round(d.rows + (e.clientY - d.y) / d.dy)), cols: clampSize(Math.round(d.cols + (e.clientX - d.x) / d.dx)) };
          if (size.rows === d.size.rows && size.cols === d.size.cols) return;
          d.size = size;
          onPreview(size);
        }}
        onPointerUp={() => end(true)}
        onPointerCancel={() => end(false)}
        onKeyDown={(e) => {
          const step = { ArrowRight: [0, 1], ArrowLeft: [0, -1], ArrowDown: [1, 0], ArrowUp: [-1, 0] }[e.key];
          if (!step) return;
          e.preventDefault();
          onResize(clampSize(matrix.rows + step[0]), clampSize(matrix.cols + step[1]));
        }}>
        <svg viewBox="0 0 10 10" className="h-2.5 w-2.5" aria-hidden="true">
          <path d="M9 1 1 9M9 5 5 9" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" fill="none" />
        </svg>
      </button>
      {dragging && (
        <span className="pointer-events-none absolute left-full top-full ml-1 whitespace-nowrap rounded bg-graph px-1 text-[0.75rem] tabular-nums text-muted shadow-sm">
          {matrix.rows}×{matrix.cols}
        </span>
      )}
    </div>
  );
}

/** A matrix result set as a bracketed grid, columns aligned on the decimal point. */
export function MatrixView({ rows, source }: { rows: number[][]; source: string }) {
  const settings = resultFormat(source, useGraph((s) => s.settings), useGraph.getState().rows);
  const shown = rows.slice(0, 12).map((r) => r.slice(0, 12));
  const clipped = rows.length > 12 || (rows[0]?.length ?? 0) > 12;
  return (
    <div className="-mt-0.5 mb-1 ml-0.5 flex items-center gap-1.5 text-[0.9375rem] text-muted">
      <span>=</span>
      <div className="relative min-w-0 px-1.5 py-0.5">
          <span className="absolute inset-y-0 left-0 w-[5px] border-y border-l border-current" />
          <span className="absolute inset-y-0 right-0 w-[5px] border-y border-r border-current" />
          <div className="paper-scroll overflow-x-auto">
          <table>
            <tbody>
              {shown.map((r, i) => (
                <tr key={i}>{r.map((x, j) => <td key={j} className="px-1.5 text-right tabular-nums leading-snug">{num(x, settings)}</td>)}</tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
      {clipped && <span className="text-[0.8125rem] italic">{rows.length}×{rows[0]?.length}</span>}
    </div>
  );
}
