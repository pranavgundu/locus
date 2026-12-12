import type { SceneRow } from "../../lib/types";
import type { EngineRequest, PlanDelta, PrepareResult, PreparedScene } from "./protocol";
import { RowGeometryCache } from "./row-cache";
import { pool } from "./runtime";
import { cachedPlanText, setPlanText, textKey } from "./plan-text";
import { capChunks, CostModel, lptAssign, refinementConcurrency, sceneConcurrency } from "./scheduling";

let prepared: { source: string; document: unknown; latex: boolean; key: string; result: Promise<PreparedScene> } | null = null;
/** Measured sampling time per row, steering how rows are split across workers. */
const costs = new CostModel();
/** Worker session key of each plan this module prepared; samples of it reuse installed sessions. */
const planKeys = new WeakMap<object, string>();
/** How the worker that prepared a plan got from its previous plan to it; other workers holding that one need only this. */
const planDeltas = new WeakMap<object, PlanDelta>();
/** Sampled rows of earlier plans, so a changed document resamples only the rows it changed. */
const rowCache = new RowGeometryCache();

/** One preparation per document, shared by the scene, its refinement tiles and key points. */
export function browserPrepare(document: unknown, latex: boolean) {
  // The same document object needs no new serialization to be recognised.
  if (prepared && prepared.document === document && prepared.latex === latex) return prepared;
  const source = JSON.stringify([document, latex]);
  if (prepared?.source !== source) {
    // Workers are sent a short id, not the document text.
    const key = textKey(source);
    const result = pool
      .run<PrepareResult>({
        action: "prepare",
        key,
        request: { operation: "prepare_scene", document, latex },
      })
      .then(({ plan, delta, json }) => {
        if (plan && typeof plan === "object") {
          planKeys.set(plan, key);
          if (json !== undefined) setPlanText(plan, json);
          if (delta) planDeltas.set(plan, delta);
        }
        return plan as PreparedScene;
      });
    prepared = { source, document, latex, key, result };
    void result.catch(() => { if (prepared?.result === result) prepared = null; });
  }
  return prepared;
}

/** A stale preparation keeps running for reuse; an aborted caller stops waiting for it. */
function abortable<T>(promise: Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) return promise;
  signal.throwIfAborted();
  return new Promise<T>((resolve, reject) => {
    const abort = () => reject(signal.reason ?? new DOMException("Calculation cancelled", "AbortError"));
    signal.addEventListener("abort", abort, { once: true });
    promise.then(resolve, reject).finally(() => signal.removeEventListener("abort", abort));
  });
}

export async function browserScene(
  request: EngineRequest,
  signal?: AbortSignal,
) {
  const viewport = request.viewport as {
    x_min: number;
    x_max: number;
    y_min: number;
    y_max: number;
  };
  if (
    !viewport ||
    ![viewport.x_min, viewport.x_max, viewport.y_min, viewport.y_max].every(
      Number.isFinite,
    )
  )
    throw new Error("viewport bounds must be finite");
  if (viewport.x_min >= viewport.x_max || viewport.y_min >= viewport.y_max)
    throw new Error("viewport bounds must have positive width and height");
  const { key, result } = browserPrepare(request.document, Boolean(request.latex));
  const plan = await abortable(result, signal);
  if (plan.fallback) return pool.run({ action: "execute", request }, 1, signal);
  if (!plan.graphs.length) return { rows: plan.rows };
  // Rows whose inputs, viewport and options match an earlier sample keep that
  // geometry; only the others are sampled.
  const configuration = JSON.stringify([request.viewport, request.options ?? null]);
  const { reused, dirty } = rowCache.split(plan, configuration);
  const dirtyIds = new Set(dirty);
  const graphs = plan.graphs.filter((g) => dirtyIds.has(g.id));
  const rows = new Map<string, SceneRow>(reused);
  if (graphs.length) {
    const concurrency = sceneConcurrency(
      graphs.map((g) => g.kind.type),
      pool.limit,
    );
    // Give each worker a balanced set of rows, weighted by measured time where
    // there is one. All definitions were evaluated together once, so cross-row
    // functions, sliders and random seeds survive.
    const optionsKey = JSON.stringify(request.options ?? null);
    const items = graphs.map((g) => ({ key: `${g.id}|${g.kind.type}|${optionsKey}`, kind: g.kind.type }));
    const { weights, measured } = costs.weights(items);
    let bins = lptAssign(weights, concurrency);
    // A running WASM job cannot be cancelled, so keep each near one measured worker
    // startup (the price of abandoning it); rows are never split.
    const startup = pool.startupCost;
    if (measured && startup !== null) bins = capChunks(bins, weights, Math.max(startup, 4));
    // With a heavy graph present each row is its own job, so the heavy ones overlap and
    // progress shows per row. Once costs are measured, consecutive cheap rows share a
    // job up to the same cap instead of paying one message round trip each.
    const perRow =
      concurrency > 1 &&
      graphs.some((g) =>
        /implicit|inequality|region|surface/.test(g.kind.type),
      );
    const jobs = !perRow
      ? bins
      : measured && startup !== null
        ? capChunks([graphs.map((_, i) => i)], weights, Math.max(startup, 4))
        : graphs.map((_, i) => [i]);
    const delta = planDeltas.get(plan);
    const sampled = await Promise.all(
      jobs.map((job) =>
        pool.run<{ rows: SceneRow[] }>(
          {
            action: "sample",
            key,
            prepared: plan,
            preparedJson: cachedPlanText(plan),
            delta,
            ids: job.map((i) => graphs[i].id),
            viewport: request.viewport,
            options: request.options,
          },
          concurrency,
          signal,
          false,
          (ms) => costs.attribute(job.map((i) => items[i]), ms),
        ),
      ),
    );
    const fresh = sampled.flatMap((part) => part.rows);
    for (const row of fresh) rows.set(row.id, row);
    rowCache.store(plan, configuration, fresh);
  }
  return { rows: plan.rows.map((row) => rows.get(row.id) ?? row) };
}

let tileSequence = 0;
export function browserSample(request: EngineRequest, signal?: AbortSignal) {
  const plan = request.prepared as PreparedScene;
  let key = planKeys.get(plan);
  if (!key) {
    key = `tile:${++tileSequence}`;
    planKeys.set(plan, key);
  }
  const ids = Array.isArray(request.ids) ? (request.ids as string[]) : plan.graphs.map((g) => g.id);
  return pool.run(
    {
      action: "sample",
      key,
      prepared: plan,
      preparedJson: cachedPlanText(plan),
      delta: planDeltas.get(plan),
      ids,
      viewport: request.viewport,
      options: request.options,
    },
    // Refinement keeps refinementConcurrency(limit) tile jobs outstanding; allow the pool that many workers.
    refinementConcurrency(pool.limit),
    signal,
    request.priority === "interactive",
  );
}
