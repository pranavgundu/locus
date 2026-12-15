import { expect, test } from "bun:test";
import { refineScene, TileStore } from "../../src/engine/refinement";
import type { GraphOutput, SceneRow } from "../../src/lib/types";

const bounds = { x_min: -10, x_max: 10, y_min: -10, y_max: 10 };
const graph = (quality: "partial" | "complete"): GraphOutput => ({ id: "g", segments: [], contours: [[{ x: -10, y: 3 }, { x: 10, y: 3 }]],
  points: [], inequality_mesh: [], connected_paths: [], polygons: [], polygon_mesh: [], boundary_style: null, styled_contours: [], data_plot: null, quality });
const row = (g = graph("partial")): SceneRow => ({ id: "g", value: null, error: null, missing: [], graph: g });
const plan = (print?: string) => ({ rows: [row()], graphs: [{ id: "g", kind: { type: "implicit" } }], context: {}, ...(print ? { fingerprints: { g: print } } : {}) });
const run = (prepared: ReturnType<typeof plan>, extra: object) => {
  let calls = 0;
  const done = refineScene({ prepared, rows: new Map([["g", row()]]), bounds, visible: bounds, width: 800, height: 600, cancelled: () => false,
    sample: async (_p, b) => { calls++; return { rows: [row(graph(b.x_max - b.x_min > 3 ? "partial" : "complete"))] }; },
    publish: () => {}, ...extra });
  return done.then(() => calls);
};

test("a caller-owned store keeps tiles across plan objects while the fingerprint and cache key match", async () => {
  const store = new TileStore();
  const first = await run(plan("f1"), { cacheKey: "k", store });
  expect(first).toBeGreaterThan(0);
  expect(await run(plan("f1"), { cacheKey: "k", store })).toBe(0);
  expect(await run(plan("f2"), { cacheKey: "k", store })).toBe(first);
  expect(await run(plan("f1"), { cacheKey: "other", store })).toBe(first);
  expect(await run(plan("f1"), { cacheKey: "k", store, width: 801 })).toBeGreaterThan(0);
  // A tile is the same whatever part of it is on screen, so a different view reuses it.
  expect(await run(plan("f1"), { cacheKey: "k", store, visible: { x_min: -9, x_max: 9, y_min: -9, y_max: 9 } })).toBeLessThan(first);
  // No fingerprint, no key, or no store: nothing carries over.
  expect(await run(plan(), { cacheKey: "k", store })).toBe(first);
  expect(await run(plan("f1"), { store })).toBe(first);
});

test("a bounded store drops its oldest tiles", () => {
  const store = new TileStore(2), g = graph("complete");
  store.set("a", g); store.set("b", g); store.get("a"); store.set("c", g);
  expect(store.get("b")).toBeUndefined(); expect(store.get("a")).toBe(g); expect(store.size).toBe(2);
});

test("the tile store is bounded by estimated points as well as count, and a document load clears it", () => {
  const big = { ...graph("complete"), segments: [Array.from({ length: 600 }, (_, i) => ({ x: i, y: 0 }))] } as GraphOutput;
  const store = new TileStore(100, 1000);
  store.set("a", big); store.set("b", big);
  expect(store.get("a")).toBeUndefined(); // 2 x ~600 points exceeds the 1000 budget
  expect(store.get("b")).toBe(big);
  expect(store.points).toBeLessThanOrEqual(1000);
  store.set("c", big); store.set("c", big); // re-setting does not double count
  expect(store.points).toBeLessThanOrEqual(1000);
  const s = new TileStore();
  s.set("t", big);
  expect(s.noteDocument(["a", "b", "c"])).toBe(false); // first document
  expect(s.noteDocument(["a", "b", "d"])).toBe(false); // an edit
  expect(s.size).toBe(1);
  expect(s.noteDocument(["x", "y", "z"])).toBe(true); // a different document
  expect(s.size).toBe(0); expect(s.points).toBe(0);
});
