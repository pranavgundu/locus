import type { SceneRow } from "../lib/types";
import type { Color, ExpressionRow, ImageField, ImageRow, MatrixGrid, ParametricDomain, Row, TableRow } from "../state/model";
import { IMAGE_FIELDS, folderPath, hiddenFolderIds } from "../state/model";

export type EngineExpression = { id: string; source: string; disabled?: boolean };

/** What a graph id draws and how; synthetic ids (tables, pdfs) borrow a list row's style. */
export type GraphStyle = {
  owner: string;
  color: Color;
  hidden: boolean;
  lineStyle: ExpressionRow["lineStyle"];
  lineWidth: number;
  opacity: number;
  contours?: number;
  verticalContours?: number;
  colorField?: string;
  pointStyle?: ExpressionRow["pointStyle"];
  pointSize?: number;
  pointOpacity?: number;
  pointOutline?: boolean;
  hidePoints?: boolean;
  connectPoints?: boolean;
  fillOpacity?: number;
  hideLines?: boolean;
  /** Ids of the show-when conditions this graph depends on: its row's and its folders'.
   *  While any is false it is not drawn (see `withConditions` in scene.ts). */
  when?: string[];
};

type Shade = { pdf: string; lo: number; hi: number; owner: string; color: Color };

/** Engine-side options of a `~` row; `warm_start` is added by the scene runner. */
export type EngineRegression = { log_mode: boolean; residual_variable?: string };

export type BuiltDocument = {
  expressions: EngineExpression[];
  regressions: Record<string, EngineRegression>;
  styles: Map<string, GraphStyle>;
  shades: Shade[];
  /** Color fields by graph id, for rows that paint their graph by position. */
  colors: Record<string, string>;
  /** Point label templates that interpolate `${expr}`, resolved by the engine. */
  labels: Record<string, string>;
  /** Ids of the rows that hold a table column: a cell with an error there counts as empty (see `tableProblems`). */
  tables: string[];
};

const NAME = String.raw`[A-Za-z](?:_\{?[A-Za-z0-9]+\}?|_[A-Za-z0-9])?`;
const IDENT = new RegExp(`^${NAME}$`);
const DIST = String.raw`\\operatorname\{(?:normaldist|uniformdist|tdist|chisqdist|binomialdist|poissondist|geodist|discretedist)\}`;
const NAMED_DIST = new RegExp(`^(${NAME})=${DIST}`);
const DEFINES = new RegExp(`^(${NAME})\\s*=(?!=)`);
const CDF = new RegExp(`^(${NAME})\\.\\\\operatorname\\{cdf\\}\\\\left\\((-?[0-9.]+),(-?[0-9.]+)\\\\right\\)$`);

export const isIdentifier = (latex: string) => IDENT.test(latex.trim());

function namedDistribution(latex: string): string | null {
  const match = NAMED_DIST.exec(latex);
  if (!match) return null;
  const rest = latex.slice(match[0].length).replace(/\\(?:left|right)/g, "").trim();
  if (!rest.startsWith("(")) return null;
  let depth = 0;
  for (let i = 0; i < rest.length; i++) {
    if (rest[i] === "(") depth++;
    if (rest[i] === ")" && --depth === 0) return rest.slice(i + 1).trim() ? null : match[1];
  }
  return null;
}

/** Folder visibility hides members, at any depth, without removing their definitions. */
const hiddenFolders = hiddenFolderIds;

/** With the decimal-comma setting on, a whole number written with a comma (`3,14`, `-0,5`), alone or
 *  after `name=`, reads as a decimal. A comma anywhere else (inside brackets, parentheses, or with
 *  other terms) stays a separator, because `(3,14)` and `[3,14]` cannot be told from a number. */
export const readDecimalComma = (latex: string) =>
  latex.replace(/^(\s*(?:[A-Za-z](?:_\{?[A-Za-z0-9]+\}?)?\s*=\s*)?[-−]?\d+),(\d+\s*)$/, "$1.$2");

const EMPTY_CELL = "\\frac{0}{0}";
/** Names the engine keeps for the graph itself or a constant, so a column cannot take them. */
const RESERVED = /^[xyzre]$/;
const columnName = (latex: string) => isIdentifier(latex) && !RESERVED.test(latex.trim()) ? latex.trim().replace(/[{}]/g, "") : null;

/** What is wrong with a table, in the engine's words or ready to read (`prettyError` suits both).
 *  `cells[column]` maps a row index to its problem; `headers` maps a column index to its problem. */
export type TableProblems = { cells: Map<number, string>[]; headers: Map<number, string> };

/** Problems of each cell and header of a table. A cell listed here is left out of the graph, of lists
 *  and of fits, along with nothing else; a column listed in `headers` defines no list at all.
 *  `scene` is the scene result's `rows`; without it only problems visible in the text are found. */
export function tableProblems(t: TableRow, scene?: Map<string, SceneRow>, decimalComma?: boolean): TableProblems {
  const headers = new Map<number, string>(), names = new Set<string>();
  const cells = t.columns.map((col, i) => {
    const found = new Map<number, string>();
    const row = scene?.get(columnId(t.id, i)), name = columnName(col.latex);
    if (name === null) {
      const header = col.latex.trim();
      if (header || col.values.some(v => v.trim())) {
        headers.set(i, !header ? `This column needs a name, like ${i ? `y_${i}` : "x_1"}`
          : RESERVED.test(header) ? `“${header}” has its own meaning on the graph; name the column ${header}_1, for example`
          : "A column name is one letter, with a subscript if you like, such as x_1");
      }
    } else if (names.has(name)) headers.set(i, `Another column of this table is already named ${name}`);
    else if (row?.error) headers.set(i, row.error);
    if (name) names.add(name);
    col.values.forEach((value, j) => {
      const cell = decimalComma ? readDecimalComma(value.trim()) : value.trim();
      const problem = cell && cellProblem(cell);
      if (problem) found.set(j, problem);
    });
    for (const { index, error } of row?.cells ?? []) if (col.values[index]?.trim() && !found.has(index)) found.set(index, error);
    return found;
  });
  return { cells, headers };
}

/** The engine row that defines a table's column as a list. */
const columnId = (table: string, column: number) => `${table}#c${column}`;

/** `taken` holds the names defined by the rows above, to which this table's columns are added. */
function tableExpressions(t: TableRow, hidden: boolean, out: BuiltDocument, taken: Set<string>, decimalComma?: boolean) {
  const [first, ...rest] = t.columns;
  // Trim only shared trailing blanks. Interior/missing cells must stay undefined,
  // otherwise x/y pairs and regression observations silently shift rows.
  const length = Math.max(0, ...t.columns.map(col => col.values.reduce((n, v, i) => v.trim() ? i + 1 : n, 0)));
  const owned = t.columns.map((col, i) => {
    const name = columnName(col.latex);
    if (name === null) return false;
    const values = Array.from({ length }, (_, j) => {
      const cell = decimalComma ? readDecimalComma(col.values[j]?.trim() ?? "") : col.values[j]?.trim();
      return cell && isSingleValue(cell) ? `\\left(${cell}\\right)` : EMPTY_CELL;
    });
    const id = columnId(t.id, i);
    out.expressions.push({ id, source: `${col.latex}=\\left[${values.join(",")}\\right]` });
    out.tables.push(id);
    // A name that is already defined keeps its first meaning, so this column's points would be someone else's.
    const free = !taken.has(name);
    taken.add(name);
    return free;
  });
  if (!first || !owned[0]) return;
  rest.forEach((col, i) => {
    if (!owned[i + 1]) return;
    const id = `${t.id}#p${i + 1}`;
    out.expressions.push({ id, source: `\\left(${first.latex},${col.latex}\\right)` });
    out.styles.set(id, { owner: t.id, color: col.color, hidden: hidden || !!t.hidden || col.hidden, lineStyle: "solid", lineWidth: 2.5, opacity: 1, pointStyle: col.pointStyle, pointSize: col.pointSize });
  });
}

/** The letters of calculator LaTeX that are variables: commands (`\left`, `\sqrt`), operator
 *  names and subscripted names (`t_{1}`) removed. Each letter left is a one-letter variable,
 *  so `at` is a times t. */
const variableLetters = (latex: string) => latex
  .replace(/\\operatorname\{[^{}]*\}/g, " ")
  .replace(/(\\[A-Za-z]+|[A-Za-z])_(\{[^{}]*\}|[A-Za-z0-9])/g, " ")
  .replace(/\\[A-Za-z]+/g, " ");
/** Whether a one-letter name (`t`) or a command name (`\theta`) occurs as a variable. */
const hasName = (latex: string, name: string) => name.startsWith("\\")
  ? new RegExp(`\\${name}(?![A-Za-z])`).test(latex)
  : variableLetters(latex).includes(name);

/** The engine's parameter choice for a coordinate pair (see `detect_parameter`). */
function curveParameter(latex: string, defined: Set<string>) {
  return [["t", "t"], ["u", "u"], ["v", "v"], ["c", "c"], ["theta", "\\theta"]]
    .find(([name, tex]) => !defined.has(name) && hasName(latex, tex))?.[1] ?? "t";
}

const hasFor = (latex: string) => /(^|[^A-Za-z])for(?![A-Za-z])/.test(latex);
/** A curve body in its parameter: `(x(t), y(t))`, `polar(1+t,2t)`, or a named path `P(t)`.
 *  Definitions (`P(t)=…`) are excluded: bounding one turns it into a curve and undefines `P`. */
const isCurve = (latex: string, parameter: string) => !hasTopLevel(latex, "=") && hasName(latex, parameter);

/** Whether the bound field applies; `parameter` is the engine's (`theta`, not `\theta`). */
export const takesBounds = (latex: string, parameter: string) =>
  !hasFor(latex) && isCurve(latex, parameter === "theta" ? "\\theta" : parameter);

/** A curve plus bounds becomes the engine's `… for a≤t≤b` declaration. */
function withDomain(latex: string, domain: ParametricDomain | undefined, defined: Set<string>) {
  const parameter = curveParameter(latex, defined);
  if (!domain || !isCurve(latex, parameter) || hasFor(latex)) return latex;
  const min = domain.min.trim() || "0", max = domain.max.trim() || "1";
  return `${latex}\\,for\\,${min}\\le ${parameter}\\le ${max}`;
}

/** A surface in `u` and `v` plus bounds becomes `… for a≤u≤b, c≤v≤d`. */
function withSurfaceDomain(latex: string, domain: ExpressionRow["surfaceDomain"]) {
  if (!domain || hasFor(latex) || hasTopLevel(latex, "=") || !hasName(latex, "u") || !hasName(latex, "v")) return latex;
  const bound = (d: ParametricDomain, name: string) => `${d.min.trim() || "0"}\\le ${name}\\le ${d.max.trim() || "1"}`;
  return `${latex}\\,for\\,${bound(domain.u, "u")},${bound(domain.v, "v")}`;
}

/** Typed bounds and cells (`2pi`, `-1.5`, `a`) become LaTeX for the engine; LaTeX shows back as plain text. */
export const boundLatex = (text: string) => text.trim().replace(/−/g, "-").replace(/π|(?<![A-Za-z\\])pi(?![A-Za-z])/g, "\\pi ")
  .replace(/[*·]/g, "\\cdot ").trim();
export const boundText = (latex: string) => latex.replace(/\\pi\s*/g, "π").replace(/\\cdot\s*/g, "·").trim();

/** `matrix([[a,b],[c,d]])` for a grid. Each cell is parenthesized so a stray comma cannot reshape the matrix. */
export const matrixLatex = (m: MatrixGrid) =>
  `matrix\\left(\\left[${m.cells.map((r) => `\\left[${r.map((c) => `\\left(${boundLatex(c) || "0"}\\right)`).join(",")}\\right]`).join(",")}\\right]\\right)`;

/** What the engine reads for a row: its typed text, then its matrix grid if it has one, then whatever follows the grid. */
export function rowSource(row: ExpressionRow) {
  const typed = row.latex.trim();
  if (!row.matrix) return typed;
  // A command such as `\cdot` must not run into the word `matrix`.
  return `${typed}${/[A-Za-z]$/.test(typed) ? " " : ""}${matrixLatex(row.matrix)}${row.matrixAfter?.trim() ?? ""}`;
}

/** Engine row id for one placement field of an image row. */
export const imageFieldId = (row: string, field: ImageField) => `${row}#${field}`;

/**
 * Whether a show-when condition lets its rows draw: true, or a number other than 0. False,
 * 0 and undefined hide them. A condition still being worked out, or one with an error, hides
 * nothing; the error shows where the condition is typed.
 */
export function conditionHolds(row: SceneRow | undefined): boolean {
  if (!row || row.error || !row.value) return true;
  const v = row.value;
  if (v.type === "bool") return v.value === true;
  if (v.type === "number") return typeof v.value === "number" && Number.isFinite(v.value) && v.value !== 0;
  return v.type !== "undefined";
}

/** The result with every graph whose show-when conditions do not all hold marked hidden. */
export function withConditions<T extends { rows: Map<string, SceneRow>; doc: BuiltDocument }>(result: T): T {
  let styles: Map<string, GraphStyle> | null = null;
  for (const [id, style] of result.doc.styles) {
    if (style.hidden || !style.when || style.when.every((c) => conditionHolds(result.rows.get(c)))) continue;
    styles ??= new Map(result.doc.styles);
    styles.set(id, { ...style, hidden: true });
  }
  return styles ? { ...result, doc: { ...result.doc, styles } } : result;
}

/** The hidden expression that evaluates a row's show-when condition. */
export const conditionId = (row: string) => `${row}#when`;

/** The conditions a row depends on: its own and every enclosing folder's, innermost first. */
export function conditionsFor(rows: Row[] | Map<string, Row>, row: Row): string[] {
  const byId = rows instanceof Map ? rows : new Map(rows.map((r) => [r.id, r]));
  return [row.id, ...folderPath(byId, row)]
    .filter((id) => byId.get(id)?.showWhen?.trim() && byId.get(id)?.kind !== "note")
    .map(conditionId);
}

/** An image's placement fields are ordinary expressions (they may use sliders), evaluated
 *  without being drawn. */
function imageExpressions(row: ImageRow, out: BuiltDocument) {
  for (const field of IMAGE_FIELDS) {
    const source = row[field].trim();
    if (!source) continue;
    const id = imageFieldId(row.id, field);
    out.expressions.push({ id, source: isSingleValue(source) ? `\\left(${source}\\right)` : "\\frac{0}{0}" });
    out.styles.set(id, { owner: row.id, color: "ink", hidden: true, lineStyle: "solid", lineWidth: 2.5, opacity: 1 });
  }
}

/** A relation (`=`, `<`, `\\le`, …) in x and y that does not yet mention z: the rows
 *  Desmos 3D offers to extend from a curve or region to a surface or solid. */
export function extendableTo3d(latex: string) {
  const [relation] = splitRestrictions(latex);
  // A function definition (`f(x)=x^2`) would only be redefined by an added term.
  if (/^\s*[A-Za-z](?:_\{?\w+\}?)?\\left\(/.test(relation)) return false;
  // `\rho=3` is a surface already, and so is anything else written in \rho or \phi.
  if (hasName(relation, "\\rho") || hasName(relation, "\\phi")) return false;
  return /=|<|>|\\le(?![A-Za-z])|\\ge(?![A-Za-z])/.test(relation) && !/\\to(?![A-Za-z])|\\sim|~/.test(relation)
    && !hasName(relation, "z") && !hasFor(relation);
}

/** `y=x^2` → `y=x^2+0z`, the form Desmos documents for extending a curve to 3D: the
 *  equation then holds for every z. Trailing restrictions keep their place. */
export function extendTo3d(latex: string) {
  if (!extendableTo3d(latex)) return latex;
  const [relation, restrictions] = splitRestrictions(latex);
  return `${relation}+0z${restrictions}`;
}

/** The relation and the `\\left\\{…\\right\\}` restriction groups that end the row. */
function splitRestrictions(latex: string): [string, string] {
  let relation = latex.trimEnd(), restrictions = "";
  while (relation.endsWith("\\right\\}")) {
    const sized = [...relation.matchAll(/\\(left|right)(?![A-Za-z])/g)];
    let depth = 0, start = -1;
    for (let i = sized.length - 1; i >= 0; i--) {
      depth += sized[i][1] === "right" ? 1 : -1;
      if (depth === 0) { start = sized[i].index!; break; }
    }
    if (start <= 0 || !relation.startsWith("\\left\\{", start)) break;
    const group = relation.slice(start), before = relation.slice(0, start).trimEnd();
    // A group with a `:` is a piecewise value (`y=\left\{x>0:1,-1\right\}`), and so is one standing right
    // after a relation sign (`y=\left\{x>0\right\}`).
    if (group.includes(":") || /(?:[=<>]|\\le|\\ge)$/.test(before)) break;
    restrictions = group + restrictions;
    relation = before;
  }
  return [relation, restrictions];
}

/** `threeD`: the graph is drawn in 3D, where rows marked `extend3d` become surfaces. */
export function buildDocument(rows: Row[], options: { threeD?: boolean; decimalComma?: boolean } = {}): BuiltDocument {
  const out: BuiltDocument = { expressions: [], regressions: {}, styles: new Map(), shades: [], colors: {}, labels: {}, tables: [] };
  const folders = hiddenFolders(rows);
  const defined = new Set(rows.flatMap((r) => {
    const m = r.kind === "expression" && /^([A-Za-z])=/.exec(r.latex.trim());
    return m ? [m[1]] : [];
  }));
  const pdfOf = new Map<string, string>();
  const taken = new Set<string>();
  for (const row of rows) {
    const folderHidden = !!row.folder && folders.has(row.folder);
    if (row.kind === "table") tableExpressions(row, folderHidden, out, taken, options.decimalComma);
    if (row.kind === "image") imageExpressions(row, out);
    if (row.kind !== "expression") continue;
    const typed = options.decimalComma ? readDecimalComma(rowSource(row)) : rowSource(row);
    const latex = options.threeD && row.extend3d ? extendTo3d(typed) : typed;
    // Actions run on click (see actions.ts); evaluating them as rows is an error.
    if (!latex || /\\to(?![a-zA-Z])|->|→/.test(latex)) continue;
    const name = DEFINES.exec(latex)?.[1].replace(/[{}]/g, "");
    if (name) taken.add(name);
    const style: GraphStyle = {
      owner: row.id, color: row.color, hidden: row.hidden || folderHidden,
      lineStyle: row.lineStyle, lineWidth: row.lineWidth, opacity: row.opacity, contours: row.contours, verticalContours: row.verticalContours,
      colorField: row.colorField?.trim() || undefined,
      pointStyle: row.pointStyle, pointSize: row.pointSize, pointOpacity: row.pointOpacity, pointOutline: row.pointOutline,
      hidePoints: row.hidePoints, connectPoints: row.connectPoints, fillOpacity: row.fillOpacity, hideLines: row.hideLines,
    };
    out.expressions.push({ id: row.id, source: topLevelComma(latex) ? `\\left[${latex}\\right]` : withSurfaceDomain(withDomain(latex, row.domain, defined), row.surfaceDomain) });
    out.styles.set(row.id, style);
    if (style.colorField) out.colors[row.id] = style.colorField;
    if (!style.hidden && row.label?.includes("${")) out.labels[row.id] = row.label;
    if (row.regression && /\\sim|~/.test(latex)) {
      out.regressions[row.id] = { log_mode: !!row.regression.logMode, residual_variable: row.regression.residualVariable };
    }
    // Bare distributions are graphed by the engine.
    const named = namedDistribution(latex);
    if (named) {
      const id = `${row.id}#pdf`;
      out.expressions.push({ id, source: named });
      out.styles.set(id, { ...style });
      pdfOf.set(named, id);
    }
  }
  // Probability rows shade the region under their distribution's density.
  for (const row of rows) {
    if (row.kind !== "expression") continue;
    const m = CDF.exec(row.latex.trim());
    const pdf = m && pdfOf.get(m[1]);
    if (m && pdf) out.shades.push({ pdf, lo: Number(m[2]), hi: Number(m[3]), owner: row.id, color: out.styles.get(pdf)!.color });
  }
  // Show-when conditions are evaluated as hidden rows, and every graph that draws lists the
  // conditions it depends on, so a folder's condition reaches everything inside it.
  const byId = new Map(rows.map((r) => [r.id, r]));
  for (const row of rows) {
    const source = row.showWhen?.trim();
    if (!source || row.kind === "note") continue;
    const id = conditionId(row.id);
    out.expressions.push({ id, source: `\\left(${source}\\right)` });
    out.styles.set(id, { owner: row.id, color: "ink", hidden: true, lineStyle: "solid", lineWidth: 2.5, opacity: 1 });
  }
  for (const style of out.styles.values()) {
    const owner = byId.get(style.owner);
    if (style.hidden || !owner) continue;
    const when = conditionsFor(byId, owner);
    if (when.length) style.when = when;
  }
  return out;
}

/** `(1,2),(3,4)`: a comma outside every bracket makes the row a list, as in Desmos. */
function topLevelComma(latex: string) {
  if (hasTopLevel(latex, "=") || /\\to(?![a-zA-Z])/.test(latex) || hasFor(latex)) return false;
  // Angle brackets also denote a vector when they surround the whole expression.
  return !/^<.*>$/s.test(latex.trim()) && hasTopLevel(latex, ",");
}

/** Delimiters may be plain or sized LaTeX, including escaped braces. */
function scanDelimiters(latex: string, visit: (text: string, i: number) => void) {
  const text = latex.replace(/\\(?:left|right)(?![A-Za-z])\s*/g, "").replace(/\\([{}])/g, "$1");
  const stack: string[] = [];
  for (let i = 0; i < text.length; i++) {
    const token = text[i];
    const open = "([{".indexOf(token), close = ")]}".indexOf(token);
    if (open >= 0) stack.push(")]}"[open]);
    else if (close >= 0) {
      if (stack.pop() !== token) return false;
    } else if (!stack.length) visit(text, i);
  }
  return !stack.length;
}

function hasTopLevel(latex: string, target: "," | "=") {
  let found = false;
  scanDelimiters(latex, (text, i) => {
    if (text[i] === target && (target === "," || (!/[<>=!]/.test(text[i - 1] ?? "") && text[i + 1] !== "="))) found = true;
  });
  return found;
}

const isSingleValue = (latex: string) => cellProblem(latex) === null;

/** Why a cell cannot be one value, as far as its text shows. */
function cellProblem(latex: string): string | null {
  if (/^[-−]?[\d.]+$/.test(latex)) return null;
  let comma = false;
  const balanced = scanDelimiters(latex, (text, i) => { if (text[i] === ",") comma = true; });
  // Table cells and image placement are values, never notebook definitions. Check
  // at every nesting level so parentheses cannot turn `a=7` into a definition.
  const assignment = /(^|[^<>=!])=(?!=)/.test(latex);
  if (!balanced) return "A bracket is missing its partner";
  if (comma) return "A cell holds one value, so it cannot contain a comma";
  return assignment ? "A cell holds a value, so it cannot contain an equals sign" : null;
}

/** Bare constants (`2+2`, `mean(L)`) evaluate but do not draw a horizontal line. */
export function drawsGraph(latex: string, valueType: string | undefined) {
  // A function of anything but x alone (`f(x,y)=…`, `g(t)=…`) is a definition, not a 2D graph.
  const def = /^[A-Za-z](?:_\{?\w+\}?)?\\left\((.*?)\\right\)=/.exec(latex.trim());
  if (def && def[1].replace(/\s/g, "") !== "x") return false;
  // The `=` of a sum's lower limit or of `with a=3` sets a variable; it is not an equation.
  const body = latex.replace(/_\{(?:[^{}]|\{[^{}]*\})*\}/g, "").replace(/\\operatorname\{with\}.*$/s, "");
  // `\le`/`\ge` only as whole commands: `\left(` must not count as a relation.
  const inequality = /[<>]|\\(?:le|ge|leq|geq)(?![a-zA-Z])/.test(body);
  // `3=4` is simply true or false; `3<4` still shades where it holds.
  if (valueType === "bool") return inequality;
  return !(valueType === "number" && !inequality && !/[=~]/.test(body));
}
