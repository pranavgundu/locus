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

// Numeric imports and the editor can store scientific notation as calculator LaTeX.
const delimitedGrid = (row: TableRow) => tableGrid(row).map((line, i) => i === 0 ? line : line.map(v =>
  v.replace(/^([+-]?(?:\d+\.?\d*|\.\d+))\s*(?:\\cdot|\\times|·|×)\s*10\^\{([+-]?\d+)\}$/, "$1e$2")));

/** RFC 4180 text: quoted where a cell holds a comma, quote or line break. */
export const tableToCsv = (row: TableRow) => delimitedGrid(row).map(line => line.map(field).join(",")).join("\r\n") + "\r\n";

/** Tab-separated text, which spreadsheets paste into cells and a Locus table pastes back. */
export const tableToTsv = (row: TableRow) => delimitedGrid(row).map(line => line.map(v => v.replace(/[\t\r\n]+/g, " ")).join("\t")).join("\n") + "\n";
