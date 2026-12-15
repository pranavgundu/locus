import { expect, test } from "bun:test";
import { SceneCache } from "../../src/engine/cache";
import type { GraphOutput, SceneRow } from "../../src/lib/types";
const entry = (vertices: number) => ({ rows: new Map<string, SceneRow>([["g", {
  id: "g", value: null, error: null, missing: [], graph: {
    segments: [], contours: [Array.from({ length: vertices }, (_, x) => ({ x, y: 0 }))],
    points: [], styled_contours: [], connected_paths: [], polygons: [], inequality_mesh: [], polygon_mesh: [],
  } as unknown as GraphOutput,
}]]) });

test("scene cache evicts by geometry budget and recency, preserves original geometry, and skips oversized scenes", () => {
  const cache = new SceneCache(10, 3);
  const a = entry(4), b = entry(4), c = entry(4);
  cache.set("a", a); cache.set("b", b);
  expect(cache.get("a")).toBe(a);
  cache.set("c", c);
  expect(cache.get("b")).toBeUndefined();
  expect(cache.get("a")).toBe(a);
  cache.set("huge", entry(11));
  expect(cache.get("huge")).toBeUndefined();
  expect(cache.get("a")).toBe(a);
  cache.set("a", entry(1)); cache.set("d", entry(5));
  expect(cache.get("a")).toBeDefined();
  expect(cache.get("d")).toBeDefined();
});

test("empty scenes are bounded by entry count", () => {
  const cache = new SceneCache(100, 2);
  for (let i = 0; i < 20; i++) cache.set(String(i), entry(0));
  expect(cache.get("0")).toBeUndefined();
  expect(cache.get("18")).toBeDefined();
  expect(cache.get("19")).toBeDefined();
});
