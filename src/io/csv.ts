import type { TableRow } from "../state/model";

/** The grid of a table row: the headers, then each data row, blank cells kept and trailing blank rows left off. */
export function tableGrid(row: TableRow): string[][] {
  const height = Math.max(0, ...row.columns.map(c => {
    let n = c.values.length;
    while (n > 0 && !(c.values[n - 1] ?? "").trim()) n--;
    return n;
  }));
  return [row.columns.map(c => c.latex), ...Array.from({ length: height }, (_, r) => row.columns.map(c => (c.values[r] ?? "").trim()))];
}

const field = (v: string) => (/[",\r\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v);

/** The value of each cell, by column then row; NaN where a cell has none. */
export type CellValues = (number[] | undefined)[];

/** Numbers as a spreadsheet reads them. Plain numbers keep the digits that were typed, scientific notation
 *  (stored as calculator LaTeX) becomes `1e5`, and math such as `\frac{1}{2}` becomes its value. */
const delimitedGrid = (row: TableRow, values?: CellValues) => tableGrid(row).map((line, i) => i === 0 ? line : line.map((v, c) => {
  const text = v.replace(/^([+-]?(?:\d+\.?\d*|\.\d+))\s*(?:\\cdot|\\times|·|×)\s*10\^\{([+-]?\d+)\}$/, "$1e$2");
  if (!text || /^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/.test(text)) return text;
  const value = values?.[c]?.[i - 1];
  return value === undefined ? text : Number.isFinite(value) ? String(value) : "";
}));

/** RFC 4180 text: quoted where a cell holds a comma, quote or line break. */
export const tableToCsv = (row: TableRow, values?: CellValues) => delimitedGrid(row, values).map(line => line.map(field).join(",")).join("\r\n") + "\r\n";

/** Tab-separated text, which spreadsheets paste into cells and a Locus table pastes back. */
export const tableToTsv = (row: TableRow, values?: CellValues) => delimitedGrid(row, values).map(line => line.map(v => v.replace(/[\t\r\n]+/g, " ")).join("\t")).join("\n") + "\n";
