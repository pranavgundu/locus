/**
 * Reading a delimited text file (CSV, TSV, semicolon-separated) into numeric table columns.
 * Pure: no document or DOM. `tableFromImport` in `table.ts` turns the result into a table row.
 */

export const MAX_IMPORT_ROWS = 10_000;
export const MAX_IMPORT_COLUMNS = 32;
export const MAX_IMPORT_BYTES = 4 * 1024 * 1024;

export type Imported = {
  /** The header cells, when the first row was taken to be one (one per kept column). */
  names: string[] | null;
  /** One array of table cell LaTeX per kept numeric column, row-aligned, `""` for a missing value. */
  columns: string[][];
  delimiter: string;
  /** True when numbers were read with a decimal comma. */
  decimalComma: boolean;
  /** Plain-language notes about what was skipped or cut. */
  messages: string[];
};

/** Split text into rows of fields, honoring quotes (`""` is a quote, and a quoted field may hold the
 *  delimiter or a line break). Blank lines are dropped. */
export function parseDelimited(text: string, delimiter: string, limit = Infinity): string[][] {
  const rows: string[][] = [];
  let row: string[] = [], field = "", quoted = false, started = false;
  const endField = () => { row.push(field); field = ""; started = false; };
  const endRow = () => {
    endField();
    if (row.some((f) => f.trim() !== "")) rows.push(row);
    row = [];
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"') { if (text[i + 1] === '"') { field += '"'; i++; } else quoted = false; }
      else field += c;
    } else if (c === '"' && !started && field === "") { quoted = true; started = true; }
    else if (c === delimiter) endField();
    else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      endRow();
      if (rows.length >= limit) return rows;
    }
    else { field += c; started = true; }
  }
  if (field !== "" || row.length) endRow();
  return rows;
}

/** One column of decimal-comma numbers (`3,05`), which a comma delimiter would cut in two. Told
 *  from two columns of integers by a leading zero after the comma, which integers are not written with. */
function isCommaColumn(text: string): boolean {
  const lines = text.split(/\r\n?|\n/).map(clean).filter(Boolean);
  return lines.every((l) => COMMA.test(l)) && lines.some((l) => /,0\d/.test(l));
}

/** Tab, then semicolon, then comma or pipe: the one that splits the first lines into the same
 *  number (above one) of fields most consistently; commas inside quotes do not count. */
export function detectDelimiter(text: string): string {
  if (isCommaColumn(text)) return ";";
  let best = ",", bestScore = 0;
  for (const d of ["\t", ";", ",", "|"]) {
    const counts = parseDelimited(text, d, 8).map(row => row.length);
    const first = counts[0] ?? 1;
    if (first < 2) continue;
    const score = counts.filter((n) => n === first).length * 1000 + first;
    if (score > bestScore) { best = d; bestScore = score; }
  }
  return best;
}

const MISSING = /^(na|n\/a|nan|null|none|nil|-|—|–|\?|#n\/a|\.)$/i;
const clean = (cell: string) => cell.replace(/[   ]/g, " ").replace(/[−–]/g, "-").trim();
const INT = /^[+-]?\d+$/;
const DOT = /^[+-]?(\d+\.\d*|\.\d+)$/;
const COMMA = /^[+-]?(\d*,\d+)$/;
const THOUSANDS_COMMA = /^[+-]?\d{1,3}(,\d{3})+(\.\d+)?$/;
const THOUSANDS_DOT = /^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$/;
const SCI_SUFFIX = /(?<=\d|\.)[eE]([+-]?\d+)$/;

/** Does the file use a decimal comma? Decided once for the whole file so a column of `1,234` is not
 *  read two ways. Semicolon files default to it when a comma shows up; others need a comma number
 *  that cannot be a thousands group (`3,14`) and no dot decimal (`3.14`) to contradict it. */
export function usesDecimalComma(cells: string[], delimiter: string): boolean {
  let comma = 0, sure = 0, dot = 0;
  for (const raw of cells) {
    const c = clean(raw).replace(/ /g, "").replace(SCI_SUFFIX, "");
    if (THOUSANDS_COMMA.test(c) && c.includes(".")) { dot++; continue; }
    if (THOUSANDS_DOT.test(c) && c.includes(",")) { sure++; comma++; continue; }
    if (COMMA.test(c)) { comma++; if (!/^[+-]?\d{1,3},\d{3}$/.test(c)) sure++; continue; }
    if (DOT.test(c) && !/^[+-]?\d{1,3}\.\d{3}$/.test(c)) dot++;
  }
  if (dot > 0 || comma === 0) return false;
  return delimiter === ";" || sure > 0;
}

/** A number as the LaTeX a table cell holds, or null when it is not a number. Empty and missing-value
 *  markers (`NA`, `-`, `#N/A`) come back as `""`. */
export function numberCell(raw: string, decimalComma: boolean): string | null {
  let c = clean(raw);
  if (c === "" || MISSING.test(c)) return "";
  c = c.replace(/ /g, "");
  const scientific = SCI_SUFFIX.exec(c);
  if (scientific) c = c.slice(0, scientific.index);
  if (decimalComma) {
    if (THOUSANDS_DOT.test(c)) c = c.replace(/\./g, "");
    c = c.replace(",", ".");
  } else if (THOUSANDS_COMMA.test(c)) c = c.replace(/,/g, "");
  if (!INT.test(c) && !DOT.test(c)) return null;
  const mantissa = c.replace(/^\+/, "").replace(/^(-?)\./, "$10.").replace(/\.$/, "");
  if (!scientific) return mantissa;
  const exponent = Number(scientific[1]);
  return Number.isFinite(exponent) ? `${mantissa}\\cdot 10^{${exponent}}` : null;
}

export const looksNumeric = (cell: string) => { const n = numberCell(cell, false) ?? numberCell(cell, true); return n !== null && n !== ""; };

/** The first row is a header when none of its cells is a number and the rows below are not all text. */
export function hasHeader(rows: string[][]): boolean {
  if (rows.length < 2) return false;
  const first = rows[0].filter((c) => c.trim() !== "");
  if (first.length === 0 || first.some(looksNumeric)) return false;
  return rows.slice(1, 50).some((r) => r.some(looksNumeric));
}

/** Read a file's text into numeric columns. Text columns are skipped (tables hold numbers) and the
 *  row and column limits are reported in `messages`. Throws a user-facing Error when nothing usable is found. */
export function importDelimited(text: string): Imported {
  const source = text.replace(/^﻿/, "");
  if (source.length > MAX_IMPORT_BYTES) throw new Error("That file is over 4 MB. Split it, or keep the rows you need.");
  const delimiter = detectDelimiter(source);
  const rows = parseDelimited(source, delimiter);
  if (rows.length === 0) throw new Error("That file is empty.");
  const header = hasHeader(rows);
  const names = header ? rows[0] : null;
  let body = header ? rows.slice(1) : rows;
  const messages: string[] = [];
  if (body.length > MAX_IMPORT_ROWS) {
    messages.push(`Kept the first ${MAX_IMPORT_ROWS.toLocaleString()} of ${body.length.toLocaleString()} rows.`);
    body = body.slice(0, MAX_IMPORT_ROWS);
  }
  const width = body.reduce((max, row) => Math.max(max, row.length), names?.length ?? 0);
  const decimalComma = usesDecimalComma(body.flat(), delimiter);
  const kept: { name: string | null; cells: string[] }[] = [];
  const skipped: string[] = [];
  for (let c = 0; c < width; c++) {
    const label = names?.[c]?.trim() || `column ${c + 1}`;
    const cells: string[] = [];
    let numeric = true;
    for (const r of body) {
      const parsed = numberCell(r[c] ?? "", decimalComma);
      if (parsed === null) { numeric = false; break; }
      cells.push(parsed);
    }
    if (numeric && cells.some((v) => v !== "")) kept.push({ name: names ? names[c]?.trim() ?? "" : null, cells });
    else skipped.push(label);
  }
  if (kept.length === 0) throw new Error("No numeric columns found in that file.");
  // `3,14` alone on every line may be one number with a decimal comma or two integers: say how it was read.
  if (!names && delimiter === "," && width === 2 && source.trim().split(/\s*[\r\n]\s*/).every((l) => /^[+-]?\d+,\d{2,}$/.test(l))) messages.push("Read each comma as a column break. For numbers with a decimal comma, add a column name as the first line.");
  if (skipped.length) messages.push(`Skipped ${skipped.length === 1 ? "text column" : "text columns"}: ${skipped.slice(0, 4).join(", ")}${skipped.length > 4 ? "…" : ""}.`);
  if (kept.length > MAX_IMPORT_COLUMNS) {
    messages.push(`Kept the first ${MAX_IMPORT_COLUMNS} of ${kept.length} columns.`);
    kept.length = MAX_IMPORT_COLUMNS;
  }
  return { names: names ? kept.map((k) => k.name ?? "") : null, columns: kept.map((k) => k.cells), delimiter, decimalComma, messages };
}
