import { expect, test } from "bun:test";
import { MAX_PASTED_LINES, pastedBlock, tableFromCells, withCells, withLines } from "../../src/lib/block";
import { expression } from "../../src/state/model";

test("one expression is left to the editor, however it is written", () => {
  for (const text of ["y=x", "y=x\n", "\r\n y=x \r\n\r\n", "1\t2", "1\t2\n", "$$\ny=x\n$$", "\\[\ny=x\n\\]",
    "\\begin{cases}\nx\\\\\ny\n\\end{cases}", "f(x,\n y)", "\\left\\{x,\ny\\right."]) expect(pastedBlock(text)).toBeNull();
});

test("lines become rows, and what spans lines stays whole", () => {
  expect(pastedBlock("y=x\r\n\r\n  y=2x \n")).toEqual({ lines: ["y=x", "y=2x"] });
  expect(pastedBlock("[0,1)\n(2,3]")).toEqual({ lines: ["[0,1)", "(2,3]"] });
  expect(pastedBlock("\\left\\{x\\right.\ny")).toEqual({ lines: ["\\left\\{x\\right.", "y"] });
  expect(pastedBlock("$$\na\n$$\n$$\nb\n$$")).toEqual({ lines: ["$$\na\n$$", "$$\nb\n$$"] });
  // A bracket that never closes takes no other line with it.
  expect(pastedBlock("f(x\ny=1\ny=2")).toEqual({ lines: ["f(x", "y=1", "y=2"] });
  // Indentation is not a column.
  expect(pastedBlock("\ty=x\n\ty=2x")).toEqual({ lines: ["y=x", "y=2x"] });
  expect(MAX_PASTED_LINES).toBeGreaterThan(100);
});

test("tab-separated cells become a table with their names, numbers and blanks", () => {
  expect(pastedBlock("1\t2\n3\t4")).toEqual({ cells: [["1", "2"], ["3", "4"]] });
  const own = tableFromCells([["x_1", "y_1"], ["1", "1,234"], ["", "sqrt(2)"]], []);
  expect(own.note).toBeUndefined();
  expect(own.table.columns.map((c) => [c.latex, ...c.values])).toEqual([["x_1", "1", ""], ["y_1", "1234", "sqrt(2)"]]);
  const named = tableFromCells([["Time", "Height"], ["1", "2"]], []);
  expect(named.note).toMatchObject({ kind: "note", text: "Pasted cells: x_1 = Time; y_1 = Height" });
  expect(() => tableFromCells([Array(40).fill("1")], [])).toThrow();
});

test("pasted rows go under the row, in its folder; a table replaces only an empty row", () => {
  const rows = [expression("a", "ink", { folder: "f" }), expression("z", "ink")];
  const lines = withLines(rows, rows[0].id, { latex: "ab" }, ["c", "d"]);
  expect(lines.rows.map((r) => [r.kind === "expression" && r.latex, r.folder])).toEqual([["ab", "f"], ["c", "f"], ["d", "f"], ["z", undefined]]);
  expect(lines.last).toBe(lines.rows[2].id);
  expect(withCells(rows, rows[0].id, [["1", "2"], ["3", "4"]]).rows.map((r) => r.kind)).toEqual(["expression", "table", "expression"]);
  const blank = [expression("", "ink")];
  expect(withCells(blank, blank[0].id, [["1", "2"], ["3", "4"]]).rows.map((r) => r.kind)).toEqual(["table"]);
});
