import { beforeAll, expect, test } from "bun:test";
import { buildDocument, tableProblems } from "../../src/engine/document";
import { FIT_MODELS, followsTemplate, isTableMacro, newTable, nextTableColumn, pasteNote, pasteTable, regressionRow, regressionSource, unfinishedFit } from "../../src/lib/table";
import { expression, type TableRow } from "../../src/state/model";
import { useGraph } from "../../src/state/store";
import init, { engine } from "../../src/wasm/locus_wasm.js";

const table = (x: string[], y: string[]): TableRow => ({ id: "t", kind: "table", columns: [
  { id: "x", latex: "x_1", values: x, color: "ink", hidden: true },
  { id: "y", latex: "y_1", values: y, color: "oxblood", hidden: false },
] });
const call = (rows: Parameters<typeof buildDocument>[0]) => JSON.parse(engine(JSON.stringify({
  operation: "scene", latex: true, document: { expressions: buildDocument(rows).expressions },
  viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 50 },
})));

// Real engine round trips, not a mock of fitting or list alignment.
beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});

test("table blanks preserve paired observations and list indices", () => {
  const t = table(["0", "", "2", "3", ""], ["1", "99", "", "7"]);
  const result = call([t]);
  expect(result.rows.every((r: any) => !r.error)).toBe(true);
  expect(result.rows[0].value.value).toHaveLength(4);
  expect(result.rows[0].value.value[1].type).toBe("undefined");
  expect(result.rows.at(-1).graph.points).toEqual([{ x: 0, y: 1 }, { x: 3, y: 7 }]);
});

test("a comma or unmatched delimiter in a single cell cannot shift subsequent observations", () => {
  const t = table(["1,2", "3)", "4", "max(1,2)"], ["10", "20", "30", "40"]);
  const result = call([t]);
  expect(result.rows[0].value.value).toEqual([
    { type: "undefined" }, { type: "undefined" }, { type: "number", value: 4 }, { type: "number", value: 2 },
  ]);
  expect(result.rows.at(-1).graph.points).toEqual([{ x: 4, y: 30 }, { x: 2, y: 40 }]);
});

test("rectangular spreadsheet paste preserves empty cells, grows columns and does not mutate input", () => {
  const t = table(["9"], ["8"]);
  const columns = pasteTable(t, 0, 1, "1\t\t3\r\n2\t−4\t5\r\n", [t]);
  expect(columns.map(c => c.values)).toEqual([["9", "1", "2"], ["8", "", "-4"], ["", "3", "5"]]);
  expect(columns[2].latex).toBe("z_1");
  expect(t.columns[0].values).toEqual(["9"]);
  expect(() => pasteTable(t, 0, 0, "0\t".repeat(40), [t])).toThrow();
});

test("new columns and regression parameters do not redefine earlier ones", () => {
  const t = table([], []);
  const columns = [...t.columns];
  for (let i = 0; i < 12; i++) columns.push(nextTableColumn(columns, [t]));
  expect(new Set(columns.map(c => c.latex)).size).toBe(columns.length);
  const first = expression(regressionSource("x_1", "y_1", "Linear", [t]), "oxblood");
  const second = regressionSource("x_1", "y_1", "Linear", [t, first]);
  expect(first.latex).toContain("a_{1}");
  expect(second).toContain("a_{2}");
});

test("every table fit preset produces parameters, statistics and a plotted curve", () => {
  const xs = [1, 2, 3, 4, 5, 6];
  const functions = {
    Linear: (x: number) => 2 * x + 1,
    Quadratic: (x: number) => 2 * x * x + 3 * x + 1,
    Cubic: (x: number) => x ** 3 + 2 * x * x + 3 * x + 1,
    Quartic: (x: number) => x ** 4 - x ** 3 + 2 * x * x + 3 * x + 1,
    Exponential: (x: number) => 2 * Math.exp(0.2 * x),
    Logarithmic: (x: number) => 2 * Math.log(x) + 1,
    Power: (x: number) => 2 * x ** 1.5,
    Logistic: (x: number) => 5 / (1 + 8 * Math.exp(-x)),
    Sinusoidal: (x: number) => 2 * Math.sin(0.9 * x + 0.5) + 1,
  };
  for (const model of FIT_MODELS) {
    const t = table(xs.map(String), xs.map(x => String(functions[model](x))));
    const fit = expression(regressionSource("x_1", "y_1", model, [t]), "oxblood");
    const r = call([t, fit]).rows.at(-1);
    expect(r.error, model).toBeNull();
    expect(r.regression.sample_count, model).toBe(6);
    expect(r.regression.r_squared, model).toBeGreaterThan(0.99999);
    expect(r.regression.rmse, model).toBeLessThan(0.001);
    expect(r.graph.segments.length, model).toBeGreaterThan(0);
  }
});

test("a fit skips incomplete rows together and updates when data changes", () => {
  const t = table(["0", "", "2", "3"], ["1", "99", "5", "7"]);
  const fit = expression(regressionSource("x_1", "y_1", "Linear", [t]), "oxblood");
  let r = call([t, fit]).rows.at(-1);
  expect(r.error).toBeNull();
  expect(r.regression.sample_count).toBe(3);
  expect(r.regression.parameters[0].value).toBeCloseTo(2);
  t.columns[1].values = ["1", "99", "9", "13"];
  r = call([t, fit]).rows.at(-1);
  expect(r.regression.parameters[0].value).toBeCloseTo(4);
});

test("template rows carry stable metadata, and parameters never collide with residual names", () => {
  const t = table(["1", "2", "3"], ["2", "4", "6"]);
  const first = regressionRow("x_1", "y_1", "Linear", [t], "oxblood");
  const second = regressionRow("x_1", "y_1", "Quadratic", [t, first], "oxblood");
  expect(first.regression).toMatchObject({ template: "Linear", index: 1, residualVariable: "e_1" });
  expect(second.regression).toMatchObject({ template: "Quadratic", index: 2, residualVariable: "e_2" });
  expect(followsTemplate(first)).toBe(true);
  expect(followsTemplate({ ...first, latex: `${first.latex}+1` })).toBe(false);
  expect(buildDocument([t, first]).regressions[first.id]).toEqual({ log_mode: false, residual_variable: "e_1" });
  // `e_k` names residuals, so no template may spend it on a parameter.
  expect(/(^|[^A-Za-z\\])e_/.test(regressionSource("x_1", "y_1", "Quartic", [t]))).toBe(false);
});

test("a regression publishes its residuals by name, ready to plot against the input", () => {
  const t = table(["1", "2", "3", "4"], ["2.1", "3.9", "6.2", "7.8"]);
  const fit = regressionRow("x_1", "y_1", "Linear", [t], "oxblood");
  const residuals = expression("\\left(x_1,e_{1}\\right)", "ink");
  const doc = buildDocument([t, fit, residuals]);
  const out = JSON.parse(engine(JSON.stringify({
    operation: "scene", latex: true, document: { expressions: doc.expressions, regressions: doc.regressions },
    viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 50 },
  })));
  const row = (id: string) => out.rows.find((r: any) => r.id === id);
  expect(row(fit.id).regression.residual_variable).toBe("e_1");
  expect(row(fit.id).regression.residuals).toHaveLength(4);
  expect(row(fit.id).regression.correlation_r).toBeGreaterThan(0.99);
  expect(row(fit.id).regression.export_source).toContain("\\cdot x");
  expect(row(residuals.id).graph.points).toHaveLength(4);
});

test("deleting a regression takes its plotted residuals with it", () => {
  const t = table(["1", "2", "3"], ["2", "4", "6"]);
  const fit = regressionRow("x_1", "y_1", "Linear", [t], "oxblood");
  const plot = expression("\\left(x_1,e_{1}\\right)", "ink");
  fit.regression!.residualsRow = plot.id;
  const keep = expression("1+1", "ink");
  const original = useGraph.getState();
  useGraph.setState({ rows: [t, fit, plot, keep] });
  try {
    useGraph.getState().removeRows([fit.id]);
    expect(useGraph.getState().rows.map(r => r.id)).toEqual([t.id, keep.id]);
  } finally {
    useGraph.setState({ rows: original.rows });
  }
});

test("the table macro needs a row that holds only the word", () => {
  expect(isTableMacro("table")).toBe(true);
  expect(isTableMacro("\\operatorname{table}")).toBe(true);
  for (const latex of ["stable", "2table", "y=table", "table+1", "tables"]) expect(isTableMacro(latex)).toBe(false);
});

test("replacing a row with a table keeps its place and folder", () => {
  const a = expression("a", "ink"), b = { ...expression("table", "ink"), folder: "f" }, c = expression("c", "ink");
  useGraph.setState({ rows: [a, b, c], selection: [b.id] });
  const made = newTable([a, c]);
  useGraph.getState().replaceRow(b.id, made);
  const s = useGraph.getState();
  expect(s.rows.map(r => r.id)).toEqual([a.id, made.id, c.id]);
  expect(s.rows[1].folder).toBe("f");
  expect(s.selection).toEqual([made.id]);
  s.undo();
  expect(useGraph.getState().rows[1].id).toBe(b.id);
});

test("pasted spreadsheet numbers are read as the importer reads them", () => {
  const t = table([], []);
  expect(pasteTable(t, 0, 0, "1,234\t-1,000.5\nn/a\t1/2\n−3\t\\sqrt{2}", [t]).map(c => c.values)).toEqual([["1234", "", "-3"], ["-1000.5", "1/2", "\\sqrt{2}"]]);
  expect(pasteTable(t, 0, 0, "1,5\t2\n2,25\t3", [t])[0].values).toEqual(["1.5", "2.25"]);
  // With decimal commas on, numbers copied from Locus still have a dot.
  expect(pasteTable(t, 0, 0, "1.234\t2,500", [t], true).map(c => c.values)).toEqual([["1.234"], ["2.500"]]);
});

test("a pasted header row names the columns or becomes a note, and never a data row", () => {
  const t = table(["", ""], ["", ""]);
  const words = "hours\tscore\n1\t52\n2\t55";
  const columns = pasteTable(t, 0, 0, words, [t]);
  expect(columns.map(c => [c.latex, c.values])).toEqual([["x_1", ["1", "2"]], ["y_1", ["52", "55"]]]);
  expect(pasteNote(columns, 0, words)?.text).toBe("x_1 = hours; y_1 = score");
  const names = "t_1\tv_1\n1\t52";
  expect(pasteTable(t, 0, 0, names, [t]).map(c => c.latex)).toEqual(["t_1", "v_1"]);
  expect(pasteNote(pasteTable(t, 0, 0, names, [t]), 0, names)).toBeNull();
  // A name in use, or a table that already holds data, keeps the columns it has.
  expect(pasteTable(t, 0, 0, names, [t, expression("t_1=3", "ink")]).map(c => c.latex)).toEqual(["x_1", "y_1"]);
  expect(pasteTable(table(["1"], ["2"]), 0, 0, names, []).map(c => c.latex)).toEqual(["x_1", "y_1"]);
  // Math above numbers is data.
  expect(pasteTable(t, 0, 0, "1/2\tpi\n1\t2", [t])[0].values).toEqual(["1/2", "1"]);
});

test("a fit with nothing after its ~ is unfinished, not wrong", () => {
  expect(unfinishedFit("y_1\\sim ")).toBe(true);
  for (const latex of ["y_1\\sim mx_1", "\\sim ", "y_1=2"]) expect(unfinishedFit(latex)).toBe(false);
});

test("a bad cell drops its own row, is marked, and never becomes a fitted value", () => {
  for (const bad of ["abc", "\\frac{n}{a}", "-", "+", "\\$5", "1,2", "a=7", "(1"]) {
    const t = table(["1", "2", "3", "4"], ["3", bad, "7", "9"]);
    const doc = buildDocument([t, expression("y_1\\sim mx_1+b", "ink", { id: "fit" })]);
    const out = JSON.parse(engine(JSON.stringify({ operation: "scene", latex: true, document: { expressions: doc.expressions, tables: doc.tables },
      viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 50 } })));
    const rows = new Map<string, any>(out.rows.map((r: any) => [r.id, r]));
    expect(rows.get("t#p1").graph.points.map((p: any) => p.x)).toEqual([1, 3, 4]);
    expect(rows.get("fit").regression.sample_count).toBe(3);
    expect(rows.get("fit").regression.parameters.map((p: any) => p.name)).toEqual(["b", "m"]);
    const problems = tableProblems(t, rows);
    expect(problems.cells.map(c => [...c.keys()])).toEqual([[], [1]]);
    expect(problems.headers.size).toBe(0);
  }
});

test("a header that cannot name a column says so and plots nothing", () => {
  for (const latex of ["2", "\\sin", "x", "y_1+1", "", "x_1"]) {
    const t = table(["1", "2"], ["3", "4"]);
    t.columns[1].latex = latex;
    expect(tableProblems(t).headers.has(1)).toBe(true);
    expect(buildDocument([t]).expressions.some(e => e.id === "t#p1")).toBe(false);
  }
  // A name defined above keeps its meaning; the engine says why the column cannot have it.
  const t = table(["1", "2"], ["3", "4"]);
  const doc = buildDocument([expression("y_1=5", "ink", { id: "a" }), t]);
  expect(doc.expressions.some(e => e.id === "t#p1")).toBe(false);
  const rows = new Map<string, any>(call([expression("y_1=5", "ink", { id: "a" }), t]).rows.map((r: any) => [r.id, r]));
  expect(tableProblems(t, rows).headers.get(1)).toContain("already defined");
  // A new column nobody has typed in is not a mistake.
  const fresh = table(["1"], []);
  fresh.columns[1].latex = "";
  expect(tableProblems(fresh).headers.size).toBe(0);
});
