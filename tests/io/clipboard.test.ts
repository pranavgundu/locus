import { expect, test } from "bun:test";
import { copyLatex, latexForRows } from "../../src/io/clipboard";
import { expression, newMatrix } from "../../src/state/model";

test("copy serialization includes structured matrix cells and the suffix", () => {
  const matrix = newMatrix(2, 2);
  matrix.cells = [["1", "2"], ["3", "4"]];
  const rows = [
    expression("A=", "ink", { id: "a", matrix, matrixAfter: "^T" }),
    expression("", "ink", { id: "b", matrix }),
  ];
  const value = latexForRows(rows);
  expect(value).toContain("A=matrix");
  expect(value).toContain("^T");
  expect(value).toContain("matrix");
  expect(value.match(/matrix/g)).toHaveLength(2);
});

test("clipboard permission failures return a visible failure result", async () => {
  const success = await copyLatex([expression("x=1")], async () => {});
  const failure = await copyLatex([expression("x=1")], async () => { throw new Error("NotAllowedError"); });
  expect(success).toBe(true);
  expect(failure).toBe(false);
});
