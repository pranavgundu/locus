import { type Imported, MAX_IMPORT_COLUMNS, MAX_IMPORT_ROWS, looksNumeric, numberCell, parseDelimited, usesDecimalComma } from "./csv";
import { tableFromImport } from "./table";
import { expression, nextInk, type ExpressionRow, type Row, type TableRow } from "../state/model";

/** Clipboard text that is more than one expression: a line each, or the cells of a spreadsheet. */
export type Block = { lines: string[] } | { cells: string[][] };

/** As many rows as one paste may add to the list. */
export const MAX_PASTED_LINES = 500;

/** What opens and closes across a line break. `[` and `(` count alike, since `[0,1)` is whole. */
const PAIRS = /\\(begin|end)\{[^{}]*\}|\\(left|right)\s*\.|\$\$|[([{)\]}]/g;

/** How many of a text's brackets, environments and `$$` are still open at its end. */
function unclosed(text: string): number {
  let depth = 0, display = false;
  for (const [token, environment, side] of text.matchAll(PAIRS)) {
    if (token === "$$") display = !display;
    else depth += environment === "begin" || side === "left" || (!environment && !side && "([{".includes(token)) ? 1 : -1;
  }
  return Math.max(0, depth) + Number(display);
}

/** Read clipboard text as several rows or a table; null when it is one expression, which the editor pastes itself.
 *  An expression written over several lines (an environment, an open bracket) stays one. */
export function pastedBlock(text: string): Block | null {
  const lines = text.replace(/\r\n?/g, "\n").split("\n").filter((line) => line.trim());
  if (lines.length < 2) return null;
  if (lines.every((line) => line.includes("\t")) && lines.some((line) => line.trim().includes("\t"))) return { cells: parseDelimited(text, "\t") };
  const pieces: string[] = [];
  for (let at = 0; at < lines.length; at++) {
    let end = at, piece = lines[at];
    while (unclosed(piece) && end + 1 < lines.length && end - at < 100) piece += `\n${lines[++end]}`;
    // A bracket nobody closes belongs to its own line.
    if (unclosed(piece)) piece = lines[at];
    else at = end;
    pieces.push(piece.trim());
  }
  return pieces.length > 1 ? { lines: pieces } : null;
}

/** A new table holding pasted cells, with a note for column names it could not use. */
export function tableFromCells(cells: string[][], rows: Row[]): { table: TableRow; note?: Row } {
  const width = Math.max(...cells.map((r) => r.length));
  if (cells.length > MAX_IMPORT_ROWS || width > MAX_IMPORT_COLUMNS) throw new Error(`Paste up to ${MAX_IMPORT_ROWS.toLocaleString()} rows and ${MAX_IMPORT_COLUMNS} columns at a time.`);
  const [first, ...rest] = cells;
  const names = first.some((c) => c.trim()) && !first.some(looksNumeric) && rest.some((r) => r.some(looksNumeric)) ? first : null;
  const body = names ? rest : cells;
  const decimalComma = usesDecimalComma(body.flat(), "\t");
  const columns = Array.from({ length: width }, (_, c) => body.map((r) => {
    const cell = r[c] ?? "";
    return numberCell(cell, decimalComma) ?? cell.trim().replace(/−/g, "-");
  }));
  const imported: Imported = { names: names && columns.map((_, c) => names[c]?.trim() ?? ""), columns, delimiter: "\t", decimalComma, messages: [] };
  return tableFromImport(imported, rows, "Pasted cells");
}

/** The list with `patch` applied to row `id` and a new expression under it for each of `more`. */
export function withLines(rows: Row[], id: string, patch: Partial<ExpressionRow>, more: string[]): { rows: Row[]; last: string } {
  const at = rows.findIndex((r) => r.id === id);
  const out = rows.map((r) => (r.id === id ? ({ ...r, ...patch } as Row) : r));
  const added: Row[] = [];
  for (const latex of more) added.push(expression(latex, nextInk([...rows, ...added]), { folder: rows[at]?.folder }));
  out.splice(at + 1, 0, ...added);
  return { rows: out, last: added.at(-1)?.id ?? id };
}

/** The list with a table of pasted cells in place of row `id`, or under it when the row holds something. */
export function withCells(rows: Row[], id: string, cells: string[][]): { rows: Row[]; table: string } {
  const at = rows.findIndex((r) => r.id === id), row = rows[at];
  const empty = row?.kind === "expression" && !row.latex.trim() && !row.matrix;
  const { table, note } = tableFromCells(cells, empty ? rows.filter((r) => r !== row) : rows);
  const added = [...(note ? [note] : []), table].map((r) => ({ ...r, folder: row?.folder }));
  const out = [...rows];
  out.splice(empty ? at : at + 1, empty ? 1 : 0, ...added);
  return { rows: out, table: table.id };
}
