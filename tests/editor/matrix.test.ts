import { beforeAll, describe, expect, test } from "bun:test";
import init, { engine } from "../../src/wasm/locus_wasm.js";
import { boundLatex, buildDocument, matrixLatex, rowSource } from "../../src/engine/document";
import { MAX_MATRIX_SIZE, expression, joinHalves, matrixHalves, newMatrix, resizeMatrix } from "../../src/state/model";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});

const grid = (cells: string[][], latex = "A=", after?: string) => expression(latex, "ink", { matrix: { rows: cells.length, cols: cells[0].length, cells }, matrixAfter: after });
const run = (rows: ReturnType<typeof grid>[]) => {
  const doc = buildDocument(rows);
  const result = JSON.parse(engine(JSON.stringify({ operation: "scene", document: { expressions: doc.expressions },
    viewport: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 } })));
  return new Map<string, { type: string; value: unknown } | null>(result.rows.map((r: any) => [r.id, r.error ? { type: "error", value: r.error } : r.value]));
};
const round = (m: unknown) => (m as number[][]).map((r) => r.map((x) => Math.round(x * 1e9) / 1e9 + 0));

describe("matrix grid", () => {
  test("a new matrix is 2×2 and blank", () => {
    expect(newMatrix()).toEqual({ rows: 2, cols: 2, cells: [["", ""], ["", ""]] });
  });

  test("resizing keeps the cells that still fit and clamps the size", () => {
    const m = { rows: 2, cols: 2, cells: [["1", "2"], ["3", "4"]] };
    expect(resizeMatrix(m, 3, 1)).toEqual({ rows: 3, cols: 1, cells: [["1"], ["3"], [""]] });
    expect(resizeMatrix(m, 2, 3).cells).toEqual([["1", "2", ""], ["3", "4", ""]]);
    expect(resizeMatrix(m, 0, 99)).toMatchObject({ rows: 1, cols: MAX_MATRIX_SIZE });
  });

  test("the engine reads the prefix and the grid as one definition", () => {
    const row = grid([["1", "2"], ["3", "4"]]);
    expect(rowSource(row)).toBe(String.raw`A=matrix\left(\left[\left[\left(1\right),\left(2\right)\right],\left[\left(3\right),\left(4\right)\right]\right]\right)`);
    expect(buildDocument([row]).expressions[0].source).toBe(rowSource(row));
  });

  test("blank cells are 0, and a comma in a cell cannot reshape the matrix", () => {
    expect(matrixLatex({ rows: 1, cols: 2, cells: [["", "1,2"]] })).toBe(String.raw`matrix\left(\left[\left[\left(0\right),\left(1,2\right)\right]\right]\right)`);
    expect(boundLatex("2pi")).toBe(String.raw`2\pi`);
  });

  test("det, rref, adj, transpose, inverse and products work on the grid's matrix", () => {
    const rows = [
      grid([["1", "2"], ["3", "4"]]),
      expression("det(A)", "ink"), expression("rref(A)", "ink"), expression("adj(A)", "ink"),
      expression("transpose(A)", "ink"), expression("A^{-1}", "ink"), expression("A*A", "ink"),
    ];
    const out = run(rows);
    expect(out.get(rows[0].id)).toEqual({ type: "matrix", value: [[1, 2], [3, 4]] });
    expect(out.get(rows[1].id)).toEqual({ type: "number", value: -2 });
    expect(round(out.get(rows[2].id)!.value)).toEqual([[1, 0], [0, 1]]);
    expect(round(out.get(rows[3].id)!.value)).toEqual([[4, -2], [-3, 1]]);
    expect(round(out.get(rows[4].id)!.value)).toEqual([[1, 3], [2, 4]]);
    expect(round(out.get(rows[5].id)!.value)).toEqual([[-2, 1], [1.5, -0.5]]);
    expect(round(out.get(rows[6].id)!.value)).toEqual([[7, 10], [15, 22]]);
  });

  test("cells take expressions, and resized grids stay valid", () => {
    const rows = [grid([["1/2", "sqrt(4)", "2pi"]], "B="), expression("rank(B)", "ink")];
    const out = run(rows);
    expect(round(out.get(rows[0].id)!.value)[0].slice(0, 2)).toEqual([0.5, 2]);
    expect(out.get(rows[1].id)).toEqual({ type: "number", value: 1 });
  });

  test("a grid with no name still evaluates, and a grid after an operator composes", () => {
    const rows = [grid([["1", "0"], ["0", "1"]], ""), grid([["1", "2"], ["3", "4"]], "2\\cdot ")];
    const out = run(rows);
    expect(out.get(rows[0].id)).toEqual({ type: "matrix", value: [[1, 0], [0, 1]] });
    expect(out.get(rows[1].id)).toEqual({ type: "matrix", value: [[2, 4], [6, 8]] });
  });

  test("a grid typed inside brackets splits the row, each half keeping its unpaired brackets plain", () => {
    expect(matrixHalves(String.raw`\tan\left(`, String.raw`\right)`)).toEqual([String.raw`\tan(`, ")"]);
    expect(matrixHalves(String.raw`f\left(g\left(2`, String.raw`\right)\right)+1`)).toEqual(["f(g(2", "))+1"]);
    // Pairs wholly on one side stay sized, and arrows are not brackets.
    expect(matrixHalves(String.raw`\left(a\right)\cdot\det\left(`, String.raw`\right)\rightarrow`))
      .toEqual([String.raw`\left(a\right)\cdot\det(`, String.raw`)\rightarrow`]);
    expect(matrixHalves("A=", "")).toEqual(["A=", ""]);
  });

  test("taking the grid away makes the brackets it split pairs again", () => {
    const pairs: [string, string][] = [
      [String.raw`\tan\left(`, String.raw`\right)`], [String.raw`f\left(g\left(2`, String.raw`\right)\right)+1`],
      [String.raw`\left(a\right)\left[1,`, String.raw`,2\right)`], ["1+", "+2"], [String.raw`\left\{`, String.raw`\right\}`],
    ];
    for (const [before, after] of pairs) expect(joinHalves(...matrixHalves(before, after))).toEqual([before, after]);
    // A bracket that never had a partner stays as it is.
    expect(joinHalves("(1", "+2")).toEqual(["(1", "+2"]);
  });

  test("functions apply to a grid inside their brackets, and text after the grid follows it", () => {
    const rows = [
      grid([["1", "2"], ["3", "4"]], "det(", ")"),
      grid([["0", "0"], ["0", "0"]], "\\cos(", ")"),
      grid([["1", "2"], ["3", "4"]], "", "\\cdot 2"),
    ];
    expect(rowSource(rows[0])).toBe(String.raw`det(matrix\left(\left[\left[\left(1\right),\left(2\right)\right],\left[\left(3\right),\left(4\right)\right]\right]\right))`);
    const out = run(rows);
    expect(out.get(rows[0].id)).toEqual({ type: "number", value: -2 });
    expect(round(out.get(rows[1].id)!.value)).toEqual([[1, 1], [1, 1]]);
    expect(round(out.get(rows[2].id)!.value)).toEqual([[2, 4], [6, 8]]);
  });
});
