import { expect, test } from "bun:test";
import { EnginePool } from "../../src/engine/backend/pool";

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

test("a panic is reported with its message, the worker is replaced, and the next job runs on a fresh one", async () => {
  let crashes = 0;
  const { pool, workers } = make(1, (m, w) => {
    if (m.key === "bad" && crashes++ === 0) {
      // As the engine worker does: the panic message first, then the trap that ends the worker.
      w.onmessage?.({ data: { id: 0, panic: "panicked at crates/core/src/x.rs:1:2:\nboom" } } as MessageEvent);
      (w.onerror as unknown as (e: { message: string }) => void)({ message: "Uncaught RuntimeError: unreachable" });
    }
    return { result: "ok", held: m.key };
  });
  await expect(pool.run(sample("bad"))).rejects.toThrow(/internal error \(panicked at crates\/core\/src\/x\.rs:1:2: boom\)/);
  expect(workers).toHaveLength(1);
  expect(await pool.run(sample("good"))).toBe("ok");
  // The failed worker was dropped and a new one started for the job after it.
  expect(workers).toHaveLength(2);
  expect(workers[1].messages.some((m) => m.key === "good")).toBe(true);
});

test("a worker failure without a panic message keeps the browser's message", async () => {
  const { pool } = make(1, (m, w) => {
    (w.onerror as unknown as (e: { message: string }) => void)({ message: "Uncaught RuntimeError: memory access out of bounds" });
    return { result: "ok", held: m.key };
  });
  await expect(pool.run(sample("k"))).rejects.toThrow("memory access out of bounds");
});
