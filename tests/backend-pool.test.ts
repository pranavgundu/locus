import { expect, test } from "bun:test";
import { EnginePool } from "../src/engine/backend/pool";
import { capChunks, CostModel, lptAssign, refinementConcurrency, workerLimit } from "../src/engine/backend/scheduling";
import { cachedPlanText, setPlanText, stringifyRequest, textKey } from "../src/engine/backend/plan-text";
import { refineScene, TileStore } from "../src/engine/refinement";
import type { GraphOutput, SceneRow } from "../src/lib/types";

/** Answers each job through `reply`; remembers what it was sent. */
class FakeWorker {
  onmessage: ((e: MessageEvent) => void) | null = null;
  onerror = null; onmessageerror = null;
  messages: any[] = [];
  constructor(private reply: (message: any, worker: FakeWorker) => object) {}
  postMessage(message: any) {
    this.messages.push(message);
    if (message.action !== "init") queueMicrotask(() => this.onmessage?.({ data: { id: message.id, ...this.reply(message, this) } } as MessageEvent));
  }
  terminate() {}
}
const make = (limit: number, reply: (m: any, w: FakeWorker) => object) => {
  const workers: FakeWorker[] = [];
  const pool = new EnginePool(limit, () => { const w = new FakeWorker(reply); workers.push(w); return w as unknown as Worker; }, () => Promise.resolve({} as WebAssembly.Module));
  return { pool, workers };
};
const sample = (key: string, extra: object = {}) => ({ action: "sample" as const, key, prepared: { n: key }, ids: ["a"], viewport: {}, ...extra });

test("a failed delta is retried once with the whole plan", async () => {
  const { pool, workers } = make(1, (m) => m.delta ? { error: "bad delta", held: null } : { result: "ok", held: m.key });
  await pool.run(sample("k1"));
  const delta = { base: "k1", json: "{}" };
  expect(await pool.run(sample("k2", { delta }))).toBe("ok");
  const sent = workers[0].messages.filter(m => m.action === "sample");
  expect(sent).toHaveLength(3);
  expect(sent[1].delta).toEqual(delta); expect(sent[1].prepared).toBeUndefined();
  expect(sent[2].delta).toBeUndefined(); expect(sent[2].prepared).toEqual({ n: "k2" });
  pool.dispose();
});

test("a delta that keeps failing is not retried forever, and other errors are not retried", async () => {
  const { pool, workers } = make(1, (m) => ({ error: "boom", held: null }));
  await expect(pool.run(sample("k1"))).rejects.toThrow("boom");
  expect(workers[0].messages.filter(m => m.action === "sample")).toHaveLength(1);
  pool.dispose();
  const again = make(1, (m) => m.key === "k1" ? { result: 1, held: "k1" } : { error: "boom", held: null });
  await again.pool.run(sample("k1"));
  await expect(again.pool.run(sample("k2", { delta: { base: "k1", json: "{}" } }))).rejects.toThrow("boom");
  expect(again.workers[0].messages.filter(m => m.action === "sample")).toHaveLength(3);
  again.pool.dispose();
});

test("the pool follows the key a worker reports holding, not the one requested", async () => {
  const { pool, workers } = make(1, (m) => m.action === "prepare" ? { result: { plan: { fallback: true } }, held: null } : { result: 1, held: m.key });
  await pool.run(sample("k1"));
  await pool.run({ action: "prepare", key: "k2", request: { operation: "prepare_scene" } });
  // The worker dropped its session in that prepare; a sample of k1 must carry the plan again.
  await pool.run(sample("k1"));
  const last = workers[0].messages.at(-1);
  expect(last.prepared).toEqual({ n: "k1" });
  pool.dispose();
});

test("the plan text replaces the plan object in what a worker is sent", async () => {
  const { pool, workers } = make(1, (m) => ({ result: 1, held: m.key }));
  await pool.run(sample("k1", { preparedJson: '{"n":"k1"}' }));
  await pool.run(sample("k1", { preparedJson: '{"n":"k1"}' }));
  const [first, second] = workers[0].messages.filter(m => m.action === "sample");
  expect(first.prepared).toBeUndefined(); expect(first.preparedJson).toBe('{"n":"k1"}');
  expect(second.prepared).toBeUndefined(); expect(second.preparedJson).toBeUndefined();
  pool.dispose();
});

test("a job reports the engine time the worker measured", async () => {
  const { pool } = make(1, (m) => ({ result: 1, elapsed: 12.5, held: m.key }));
  const seen: number[] = [];
  await pool.run(sample("k1"), 1, undefined, false, ms => seen.push(ms));
  expect(seen).toEqual([12.5]);
  pool.dispose();
});

test("measured costs replace static weights, share one unit, and are deterministic", () => {
  const model = new CostModel();
  const items = [{ key: "a", kind: "function" }, { key: "b", kind: "implicit" }, { key: "c", kind: "function" }];
  expect(model.weights(items)).toEqual({ weights: [1, 8, 1], measured: false });
  model.record("a", 40); // a function that turned out slow
  model.record("c", 2);
  const { weights, measured } = model.weights(items);
  expect(measured).toBe(true);
  expect(weights[0]).toBe(40); expect(weights[2]).toBe(2);
  expect(weights[1]).toBeCloseTo(8 * (42 / 2)); // unmeasured: static weight at the measured ms per unit
  expect(model.weights(items)).toEqual({ weights, measured });
  // The slow function now gets a worker to itself instead of sharing with the rest.
  const bins = lptAssign([40, 2, 2, 2, 2], 2);
  expect(bins[0]).toEqual([0]); expect(bins[1]).toEqual([1, 2, 3, 4]);
  model.record("a", 10);
  expect(model.weights(items).weights[0]).toBeCloseTo(0.7 * 40 + 0.3 * 10);
});

test("a job's time is charged to its rows in proportion and adds up", () => {
  const model = new CostModel();
  const items = [{ key: "a", kind: "function" }, { key: "b", kind: "implicit" }];
  model.attribute(items, 90);
  const { weights } = model.weights(items);
  expect(weights[0]).toBeCloseTo(10); expect(weights[1]).toBeCloseTo(80);
  model.attribute([items[0]], 4);
  expect(model.weights(items).weights[0]).toBeCloseTo(0.7 * 10 + 0.3 * 4);
});

test("capChunks bounds a chunk's cost without dividing a row", () => {
  const w = [5, 5, 5, 30, 1];
  expect(capChunks([[0, 1, 2, 3, 4]], w, 12)).toEqual([[0, 1], [2], [3], [4]]);
  expect(capChunks([[3]], w, 12)).toEqual([[3]]);
  expect(capChunks([[0, 1], [], [2, 4]], w, 100)).toEqual([[0, 1], [2, 4]]);
  expect(capChunks([[0, 1, 2, 3, 4]], w, 12)).toEqual(capChunks([[0, 1, 2, 3, 4]], w, 12));
});

test("refinement concurrency and pool capacity come from one rule", () => {
  for (const cores of [1, 2, 4, 5, 8, 16, 64]) {
    const limit = workerLimit(cores);
    expect(refinementConcurrency(limit)).toBe(Math.max(4, limit));
    expect(refinementConcurrency(limit)).toBeGreaterThanOrEqual(limit);
  }
});

test("a request splices a cached plan text into the same JSON value", () => {
  const plan = { rows: [1], graphs: [] };
  const request = { operation: "sample_scene", ids: ["a"], prepared: plan };
  const text = stringifyRequest(request);
  expect(JSON.parse(text)).toEqual(request);
  expect(cachedPlanText(plan)).toBe(JSON.stringify(plan));
  setPlanText(plan, '{"rows":[1],"graphs":[]}');
  expect(stringifyRequest({ prepared: plan })).toBe('{"prepared":{"rows":[1],"graphs":[]}}');
  expect(stringifyRequest({ operation: "x" })).toBe('{"operation":"x"}');
  expect(textKey("abc")).toBe(textKey("abc"));
  expect(textKey("abc")).not.toBe(textKey("abd"));
  expect(textKey("x".repeat(100000)).length).toBeLessThan(24);
});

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

test("measured times are floored so a zero reading cannot zero the scale", () => {
  const model = new CostModel();
  const items = [{ key: "a", kind: "function" }, { key: "b", kind: "implicit" }];
  model.record("a", 0);
  const { weights, measured } = model.weights(items);
  expect(measured).toBe(true);
  expect(weights[0]).toBeGreaterThan(0);
  expect(weights[1]).toBeGreaterThan(weights[0]); // an unmeasured heavier kind still outweighs it
  expect(weights[1]).toBeGreaterThan(1e-3);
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
