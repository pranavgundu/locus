import { expect, test } from "bun:test";
import { EnginePool } from "../../src/engine/backend/pool";
import { RowGeometryCache } from "../../src/engine/backend/cache";
import type { PreparedScene } from "../../src/engine/backend/protocol";
import type { GraphOutput, SceneRow } from "../../src/lib/types";

const graph = (n: number) => ({ segments: [[{ x: n, y: n }]], contours: [], styled_contours: [], connected_paths: [],
  points: [], polygons: [], inequality_mesh: [], polygon_mesh: [] }) as unknown as GraphOutput;
const row = (id: string, error: string | null = null): SceneRow => ({ id, value: null, error, graph: null, missing: [] });
const plan = (prints: Record<string, string>, errors: Record<string, string> = {}): PreparedScene => ({
  rows: Object.keys(prints).map((id) => row(id, errors[id] ?? null)),
  graphs: Object.keys(prints).map((id) => ({ id, kind: { type: "function" } })),
  context: {}, fingerprints: prints,
});
const sampled = (p: PreparedScene, ids: string[], n: number) => ids.map((id) => ({ ...p.rows.find((r) => r.id === id)!, graph: graph(n) }));

test("only rows whose fingerprint changed are dirty, and the rest keep the identical geometry", () => {
  const cache = new RowGeometryCache();
  const first = plan({ a: "1", b: "1", c: "1" });
  expect(cache.split(first, "view").dirty).toEqual(["a", "b", "c"]);
  const rows = sampled(first, ["a", "b", "c"], 1);
  cache.store(first, "view", rows);
  const second = plan({ a: "2", b: "1", c: "1" });
  const { reused, dirty } = cache.split(second, "view");
  expect(dirty).toEqual(["a"]);
  expect(reused.get("b")!.graph).toBe(rows[1].graph);
  expect(reused.get("c")!.graph).toBe(rows[2].graph);
  // Reuse is equivalent to sampling again: the same document would produce the same geometry.
  const fresh = sampled(second, ["b", "c"], 1);
  expect(reused.get("b")!.graph).toEqual(fresh[0].graph);
  expect(reused.get("c")!.graph).toEqual(fresh[1].graph);
  expect(reused.get("b")).toEqual(fresh[0]);
});

test("a different viewport or options, a missing fingerprint or a shared id is never reused", () => {
  const cache = new RowGeometryCache();
  const p = plan({ a: "1", b: "1" });
  cache.store(p, "view", sampled(p, ["a", "b"], 1));
  expect(cache.split(p, "other view").dirty).toEqual(["a", "b"]);
  expect(cache.split({ ...p, fingerprints: { a: "1" } }, "view").dirty).toEqual(["b"]);
  expect(cache.split({ ...p, fingerprints: undefined }, "view").dirty).toEqual(["a", "b"]);
  const shared = { ...p, graphs: [...p.graphs, { id: "a", kind: { type: "function" } }] };
  expect(cache.split(shared, "view").dirty).toEqual(["a", "a"]);
});

test("a reused row takes the new plan's values, and the error sampling gave it", () => {
  const cache = new RowGeometryCache();
  const first = plan({ a: "1", b: "1" });
  const failed = [{ ...sampled(first, ["a"], 1)[0], error: "bad" }, ...sampled(first, ["b"], 1)];
  cache.store(first, "v", failed);
  const next = plan({ a: "1", b: "1" }, { b: "other" });
  next.rows[1].value = { type: "number", value: 4 } as never;
  const { reused } = cache.split(next, "v");
  expect(reused.get("a")!.error).toBe("bad");
  expect(reused.get("b")!.error).toBe("other");
  expect(reused.get("b")!.value).toEqual({ type: "number", value: 4 });
});

test("removed rows and old configurations are forgotten", () => {
  const cache = new RowGeometryCache();
  const p = plan({ a: "1", b: "1" });
  cache.store(p, "v", sampled(p, ["a", "b"], 1));
  const smaller = plan({ a: "1" });
  cache.store(smaller, "v", []);
  expect(cache.split(p, "v").dirty).toEqual(["b"]);
  for (const key of ["w1", "w2", "w3"]) cache.store(p, key, sampled(p, ["a", "b"], 1));
  expect(cache.split(p, "v").dirty).toEqual(["a", "b"]);
});

class FakeWorker {
  onmessage: ((e: MessageEvent) => void) | null = null;
  onerror = null; onmessageerror = null;
  messages: any[] = [];
  postMessage(message: any) { this.messages.push(message); if (message.action !== "init") queueMicrotask(() => this.onmessage?.({ data: { id: message.id, result: message.action } } as MessageEvent)); }
  terminate() {}
}

test("a worker holding the previous plan receives only the delta; others receive the plan", async () => {
  const workers: FakeWorker[] = [];
  const pool = new EnginePool(2, () => { const w = new FakeWorker(); workers.push(w); return w as unknown as Worker; }, () => Promise.resolve({} as WebAssembly.Module));
  await Promise.all([0, 1].map((i) => pool.run({ action: "sample", key: "k1", prepared: { n: 1 }, ids: [String(i)], viewport: {} }, 2)));
  const delta = { base: "k1", json: "{}" };
  await pool.run({ action: "sample", key: "k2", prepared: { n: 2 }, delta, ids: ["0"], viewport: {} }, 2);
  const sent = workers.map((w) => w.messages.at(-1));
  const withDelta = sent.find((m) => m.delta);
  expect(withDelta.prepared).toBeUndefined();
  expect(withDelta.delta).toEqual(delta);
  // A worker that does not hold the base gets the whole plan and no delta.
  const fresh = new EnginePool(1, () => { const w = new FakeWorker(); workers.push(w); return w as unknown as Worker; }, () => Promise.resolve({} as WebAssembly.Module));
  await fresh.run({ action: "sample", key: "k2", prepared: { n: 2 }, delta, ids: ["0"], viewport: {} });
  const last = workers.at(-1)!.messages.at(-1);
  expect(last.prepared).toEqual({ n: 2 });
  expect(last.delta).toBeUndefined();
  pool.dispose(); fresh.dispose();
});
