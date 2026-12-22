import { isIdentifier } from "../engine/document";
import { hasHeader, numberCell, usesDecimalComma, type Imported } from "./csv";
import { evaluateExpression } from "./expr";
import { expression, newId, nextInk, type ExpressionRow, type NoteRow, type Row, type TableRow } from "../state/model";
import type { Value } from "./types";

/** Skip names already used anywhere in the document, including table headers. */
export function nextTableColumn(columns: TableRow["columns"], rows: Row[]) {
  const used = new Set([...columns.map(c => c.latex.replace(/[{}]/g, "")),
    ...rows.flatMap(r => r.kind === "table" ? r.columns.map(c => c.latex.replace(/[{}]/g, ""))
      : r.kind === "expression" ? r.latex.replace(/[{}]/g, "").match(/[A-Za-z]_\w+/g) ?? [] : [])]);
  const base = columns[0]?.latex.match(/_\{?(\d+)\}?$/)?.[1] ?? "1";
  let k = 0, name: string;
  const names = ["y", "z", "w", "u", "v"];
  do { name = `${names[k % names.length]}_${Number(base) + Math.floor(k++ / names.length)}`; } while (used.has(name));
  return { id: newId("c"), latex: name, values: [] as string[], color: nextInk(rows), hidden: false };
}

/** A blank two-column table whose `x_k` / `y_k` headers collide with nothing in the document. */
export function newTable(rows: Row[]): TableRow {
  // Next free x_k / y_k pair, so a second table does not redefine the first.
  const taken = new Set(rows.flatMap(r => r.kind === "table" ? r.columns.map(c => c.latex.replace(/[{}]/g, ""))
    : r.kind === "expression" ? r.latex.replace(/[{}]/g, "").match(/[A-Za-z]_\w+/g) ?? [] : []));
  let k = 1;
  while (taken.has(`x_${k}`) || taken.has(`y_${k}`)) k++;
  return {
    id: newId(), kind: "table",
    columns: [
      { id: newId("c"), latex: `x_${k}`, values: ["", ""], color: "ink", hidden: true },
      { id: newId("c"), latex: `y_${k}`, values: ["", ""], color: nextInk(rows), hidden: false },
    ],
  };
}

/** A number as a table cell or a LaTeX argument: no exponent form, 12 significant digits. */
export function numberLatex(v: number): string {
  const text = Number(v.toPrecision(12)).toString();
  const m = /^(-?[\d.]+)e([+-]?\d+)$/.exec(text);
  return m ? `${m[1]}\\cdot 10^{${Number(m[2])}}` : text;
}

/** The sample abscissas: `count` evenly spaced values from `from` to `to`, ends included. */
export function sampleXs(from: number, to: number, count: number): number[] {
  if (![from, to].every(Number.isFinite)) throw new Error("“From” and “to” need to be numbers, such as 0 and 2pi.");
  if (!Number.isFinite(count) || count < 1 || count > MAX_TABLE_SAMPLES) throw new Error(`Sample between 1 and ${MAX_TABLE_SAMPLES} points.`);
  const n = Math.floor(count);
  return Array.from({ length: n }, (_, i) => n === 1 ? from : Number((from + (to - from) * i / (n - 1)).toPrecision(12)));
}
export const MAX_TABLE_SAMPLES = 200;

/** `f(x)=…` or `f\left(x\right)=…`: the function's name and its one parameter. */
export function functionHead(latex: string): { name: string; parameter: string } | null {
  const m = /^([A-Za-z](?:_\{?\w+\}?)?)(?:\\left)?\(([a-z])(?:\\right)?\)=/.exec(latex.trim().replace(/\s+/g, ""));
  return m ? { name: m[1], parameter: m[2] } : null;
}

/** A table of `x_k` / `y_k` columns holding `xs` and `ys`; a missing or undefined value is an empty cell. */
export function tableFromSamples(xs: number[], ys: (number | null | undefined)[], rows: Row[]): TableRow {
  const table = newTable(rows);
  const cell = (v: number | null | undefined) => typeof v === "number" && Number.isFinite(v) ? numberLatex(v) : "";
  const [x, y] = table.columns;
  return { ...table, columns: [{ ...x, values: xs.map(cell) }, { ...y, values: ys.map(cell) }] };
}

const num = (v: Value | undefined) => v?.type === "number" && typeof (v as { value?: unknown }).value === "number" ? (v as { value: number }).value : null;

/** The rows of a list of numbers (indexed from 1) or of points, as an `x`/`y` table; null for any other value.
 *  A single point is a one-row table. */
export function tableFromValue(value: Value | null | undefined, rows: Row[]): TableRow | null {
  if (!value) return null;
  const points = value.type === "point" ? [value.value as [number, number]]
    : value.type === "list" && (value.value as Value[]).length && (value.value as Value[]).length <= MAX_TABLE_SAMPLES * 10 && (value.value as Value[]).every(v => v.type === "point") ? (value.value as Value[]).map(v => (v as { value: [number, number] }).value)
      : null;
  if (points) return tableFromSamples(points.map(p => p[0]), points.map(p => p[1]), rows);
  if (value.type !== "list") return null;
  const list = value.value as Value[];
  if (!list.length || list.length > MAX_TABLE_SAMPLES * 10 || !list.every(v => v.type === "number" || v.type === "undefined")) return null;
  return tableFromSamples(list.map((_, i) => i + 1), list.map(num), rows);
}

/** A table row holding imported columns, with a note listing the file's headers when they could not
 *  be used as column names (table headers are names like `x_1`, not free text). A single column gets
 *  a hidden row-number column in front so the table still has an x. */
export function tableFromImport(imported: Imported, rows: Row[], file: string): { table: TableRow; note?: NoteRow } {
  const table = newTable(rows);
  const columns = imported.columns.length === 1
    ? [Array.from({ length: imported.columns[0].length }, (_, i) => String(i + 1)), ...imported.columns]
    : imported.columns;
  const names = imported.columns.length === 1 ? [null, imported.names?.[0] ?? null] : imported.names ?? [];
  // Reuse the file's own headers when every one is a valid, unused subscripted name (`x_1`; bare `x` or `y` would shadow the graph's variables).
  const taken = new Set(rows.flatMap(r => r.kind === "table" ? r.columns.map(c => c.latex.replace(/[{}]/g, ""))
    : r.kind === "expression" ? r.latex.replace(/[{}]/g, "").match(/[A-Za-z]_\w+|\b[A-Za-z]\b/g) ?? [] : []));
  const own = names.length === columns.length && names.every(n => n !== null && n.includes("_") && isIdentifier(n) && !taken.has(n.replace(/[{}]/g, "")))
    && new Set(names).size === names.length;
  const out: TableRow["columns"] = [];
  columns.forEach((values, i) => {
    const base = i === 0 ? table.columns[0] : i === 1 ? table.columns[1] : nextTableColumn(out, rows);
    out.push({ ...base, latex: own ? names[i]! : base.latex, values });
  });
  table.columns = out;
  if (own || !imported.names) return { table };
  const list = out.map((c, i) => names[i] ? `${c.latex} = ${names[i]}` : null).filter(Boolean).join("; ");
  return { table, note: { id: newId(), kind: "note", text: `${file}: ${list}` } };
}

/** The `table` macro: a row holding only the typed word, so `stable` and `2table` stay ordinary text. */
export const isTableMacro = (latex: string) => latex.replace(/\\operatorname\{table\}/, "table").trim() === "table";

/** Spreadsheet cells as table cells: numbers lose their thousands separators and decimal commas, markers for
 *  a missing value (`NA`, `-`) become blank, and anything else stays as typed. A first row of names above
 *  numbers comes back as `names`, not as a cell. */
export function readPaste(text: string, decimalComma = false): { names: string[] | null; cells: string[][] } {
  const grid = text.replace(/\r\n?/g, "\n").replace(/\n$/, "").split("\n").map(line => line.split("\t"));
  // Math such as `1/2` is not a number to the importer, but it is a value and not a name.
  const header = hasHeader(grid) && grid[0].every(c => !c.includes("\\") && (/^[A-Za-z]$/.test(c.trim()) || evaluateExpression(c) === null));
  const body = header ? grid.slice(1) : grid;
  const commas = usesDecimalComma(body.flat(), "\t");
  const cells = body.map(line => line.map(raw => {
    // Copied from Locus, numbers have a dot even while the setting reads commas.
    const comma = commas || (decimalComma && raw.includes(",") && !raw.includes("."));
    return numberCell(raw, comma) ?? raw.trim().replace(/−/g, "-");
  }));
  return { names: header ? grid[0].map(c => c.trim()) : null, cells };
}

/** A number with thousands separators, which one cell would otherwise read as several values. */
export const isGroupedNumber = (text: string) => /^\s*[-+−]?\d{1,3}(,\d{3})+(\.\d+)?\s*$/.test(text);

/** Column names a pasted header row gives, when every one can be used; null when they need a note instead. */
function pastedNames(names: string[], table: TableRow, rows: Row[]): string[] | null {
  if (!names.every(n => n.includes("_") && isIdentifier(n)) || new Set(names).size !== names.length) return null;
  if (table.columns.some(c => c.values.some(v => v.trim()))) return null;
  const taken = new Set(rows.flatMap(r => r.id === table.id ? [] : r.kind === "table" ? r.columns.map(c => c.latex.replace(/[{}]/g, ""))
    : r.kind === "expression" ? r.latex.replace(/[{}]/g, "").match(/[A-Za-z]_\w+/g) ?? [] : []));
  return names.some(n => taken.has(n.replace(/[{}]/g, ""))) ? null : names;
}

/** What a pasted header row said, for a note above the table; null when the columns already say it. */
export function pasteNote(columns: TableRow["columns"], ci: number, text: string): NoteRow | null {
  const { names } = readPaste(text);
  if (!names) return null;
  const list = names.flatMap((n, i) => n && columns[ci + i] && !isIdentifier(n.includes("_") ? n : "") ? [`${columns[ci + i].latex} = ${n}`] : []);
  return list.length ? { id: newId(), kind: "note", text: list.join("; ") } : null;
}

/** One rectangular paste = one undo step. Preserve empty cells and row alignment. */
export function pasteTable(table: TableRow, ci: number, ri: number, text: string, rows: Row[], decimalComma = false): TableRow["columns"] {
  const { names, cells: grid } = readPaste(text, decimalComma);
  // Bound accidental huge clipboard pastes before creating thousands of inputs.
  if (grid.length > 2000 || Math.max(...grid.map(r => r.length)) + ci > 32) throw new Error("Paste up to 2,000 rows and 32 columns at a time.");
  const columns = table.columns.map(c => ({ ...c, values: [...c.values] }));
  const width = Math.max(...grid.map(r => r.length));
  while (columns.length < ci + width) columns.push(nextTableColumn(columns, rows));
  grid.forEach((line, r) => line.forEach((value, c) => {
    const values = columns[ci + c].values;
    while (values.length <= ri + r) values.push("");
    values[ri + r] = value;
  }));
  const own = names && ri === 0 ? pastedNames(names, table, rows) : null;
  own?.forEach((latex, i) => { columns[ci + i].latex = latex; });
  return columns;
}

export const FIT_MODELS = ["Linear", "Quadratic", "Cubic", "Quartic", "Exponential", "Logarithmic", "Power", "Logistic", "Sinusoidal"] as const;
export type FitModel = typeof FIT_MODELS[number];
export const isFitModel = (name: string | undefined): name is FitModel => FIT_MODELS.includes(name as FitModel);

/** `y_1 ~` with nothing after it yet: a model being written, not a mistake. */
export const unfinishedFit = (latex: string) => /^[^~]*(?:\\sim|~)\s*$/.test(latex) && !/^\s*(?:\\sim|~)/.test(latex);

/** Never `e`: `e_k` names a regression's residuals. */
const PARAMETERS = ["a", "b", "c", "d", "f"] as const;

const sourceOf = (rows: Row[]) => rows.flatMap(r => r.kind === "expression" ? [r.latex] : r.kind === "table" ? r.columns.map(c => c.latex) : []).join(" ").replace(/[{}]/g, "");

/** First parameter suffix `k` that no row mentions, so several fits can coexist without redefining one another. */
function freeIndex(rows: Row[]) {
  const source = sourceOf(rows);
  let k = 1;
  while (PARAMETERS.some(n => new RegExp(`${n}_${k}(?![0-9])`).test(source))) k++;
  return k;
}

/** First residual list `e_k` that no row mentions or has already claimed. */
function nextResidualVariable(rows: Row[]) {
  const source = sourceOf(rows);
  const claimed = new Set(rows.flatMap(r => r.kind === "expression" && r.regression?.residualVariable ? [r.regression.residualVariable] : []));
  let k = 1;
  while (new RegExp(`e_${k}(?![0-9])`).test(source) || claimed.has(`e_${k}`)) k++;
  return `e_${k}`;
}

/** `e_1` → `e_{1}`, the form the editor produces. */
export const residualLatex = (name: string) => name.replace(/_(\w+)$/, "_{$1}");

export function regressionLatex(x: string, y: string, model: FitModel, k: number): string {
  const [a, b, c, d, f] = PARAMETERS.map(n => `${n}_{${k}}`);
  const rhs: Record<FitModel, string> = {
    Linear: `${a}\\cdot ${x}+${b}`,
    Quadratic: `${a}\\cdot ${x}^{2}+${b}\\cdot ${x}+${c}`,
    Cubic: `${a}\\cdot ${x}^{3}+${b}\\cdot ${x}^{2}+${c}\\cdot ${x}+${d}`,
    Quartic: `${a}\\cdot ${x}^{4}+${b}\\cdot ${x}^{3}+${c}\\cdot ${x}^{2}+${d}\\cdot ${x}+${f}`,
    Exponential: `${a}\\cdot e^{${b}\\cdot ${x}}`,
    Logarithmic: `${a}\\cdot \\ln\\left(${x}\\right)+${b}`,
    Power: `${a}\\cdot ${x}^{${b}}`,
    Logistic: `\\frac{${c}}{1+${a}\\cdot e^{-${b}\\cdot ${x}}}`,
    Sinusoidal: `${a}\\cdot \\sin\\left(${b}\\cdot ${x}+${c}\\right)+${d}`,
  };
  return `${y}\\sim ${rhs[model]}`;
}

export function regressionSource(x: string, y: string, model: FitModel, rows: Row[]): string {
  return regressionLatex(x, y, model, freeIndex(rows));
}

/** A template regression row; the `regression` metadata is what lets its panel switch models later. */
export function regressionRow(x: string, y: string, model: FitModel, rows: Row[], color: ExpressionRow["color"], extra: Partial<ExpressionRow> = {}) {
  const k = freeIndex(rows);
  return expression(regressionLatex(x, y, model, k), color, {
    ...extra, regression: { template: model, index: k, x, y, residualVariable: nextResidualVariable(rows) },
  });
}

/** Whether the row still reads exactly as its template generated it (no hand edits). */
export function followsTemplate(row: ExpressionRow) {
  const m = row.regression;
  return !!m && isFitModel(m.template) && m.x !== undefined && m.y !== undefined && m.index !== undefined
    && regressionLatex(m.x, m.y, m.template, m.index) === row.latex;
}
