import { expect, test } from "bun:test";
import { validSavedGraph } from "../../src/io/schema";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, DEFAULT_VIEW, expression } from "../../src/state/model";

const graph = (row = expression("x=1", "ink", { id: "x" })) => ({
  title: "Enum validation", rows: [row], settings: { ...DEFAULT_SETTINGS },
  view: { ...DEFAULT_VIEW }, mode: "2d" as const, camera: { ...DEFAULT_CAMERA },
});

test("saved graph enum fields require strings rather than stringifiable arrays", () => {
  expect(validSavedGraph(graph(expression("x=1", "ink", { id: "x", lineStyle: "solid", playMode: "loop", pointStyle: "point", labelAnchor: "above" })))).toBe(true);
  for (const patch of [
    { lineStyle: ["solid"] },
    { playMode: ["loop"] },
    { pointStyle: ["point"] },
    { labelAnchor: ["above"] },
  ]) {
    expect(validSavedGraph(graph({ ...expression("x=1", "ink", { id: "x" }), ...patch }))).toBe(false);
  }
});

test("line width, point size and label size are capped", () => {
  const base = { title: "t", view: { xMin: -1, xMax: 1, yMin: -1, yMax: 1 }, rows: [] as unknown[] };
  const row = (extra: object) => ({ id: "a", kind: "expression", latex: "y=x", color: "#000000", hidden: false, lineStyle: "solid", lineWidth: 2, opacity: 1, ...extra });
  const ok = (extra: object) => validSavedGraph({ ...base, rows: [row(extra)] });
  expect(ok({})).toBe(true);
  expect(ok({ lineWidth: 1e9 })).toBe(false);
  expect(ok({ pointSize: 1e9 })).toBe(false);
  expect(ok({ labelSize: 1e9 })).toBe(false);
  expect(ok({ lineWidth: 100, pointSize: 100, labelSize: 100 })).toBe(true);
});
