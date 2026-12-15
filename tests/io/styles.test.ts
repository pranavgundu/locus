import { expect, test } from "bun:test";
import { fromDesmos } from "../../src/io/desmos";
import { validSavedGraph } from "../../src/io/schema";
import { DEFAULT_VIEW } from "../../src/state/model";

test("large imported styles can still be saved and reopened", () => {
  const graph = fromDesmos({ expressions: { list: [
    { type: "expression", latex: "y=x", lineWidth: "101", pointSize: "240", labelSize: "111", showLabel: true },
    { type: "expression", latex: "y=2x" },
  ] } });
  expect(validSavedGraph({ ...graph, view: graph.view ?? DEFAULT_VIEW })).toBe(true);
  expect(graph.rows[0]).toMatchObject({ lineWidth: 100, pointSize: 100 });
});
