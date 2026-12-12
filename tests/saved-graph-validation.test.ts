import { expect, test } from "bun:test";
import { validSavedGraph } from "../src/io/saved-graph";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, DEFAULT_VIEW, expression } from "../src/state/model";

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
