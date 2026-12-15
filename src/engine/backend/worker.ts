import init, { engine, last_panic, SceneSession } from "../../wasm/locus_wasm.js";
import type { WorkerMessage, WorkerResponse } from "./protocol";
import { pack } from "./transfer";
import { compactSurfaces } from "../mesh";
import { attachGeometry } from "./geometry";
import { compileEngine } from "./wasm";

type Request =
  | ({ id: number } & WorkerMessage)
  | { action: "init"; module: WebAssembly.Module };
const scope = globalThis as unknown as {
  addEventListener(
    type: "message",
    handler: (event: MessageEvent<Request>) => void,
  ): void;
  postMessage(message: WorkerResponse, transfer?: Transferable[]): void;
};
let ready: ReturnType<typeof init> | null = null;
let cached: { key: string; session: SceneSession } | null = null;
function install(key: string, serialized: string) {
  // Drop the old document before allocating the replacement. A failed install
  // cannot leave a stale document labelled with the new key.
  cached?.session.free();
  cached = null;
  cached = { key, session: new SceneSession(serialized) };
}
const call = (request: unknown): unknown =>
  JSON.parse(engine(JSON.stringify(request)));
let jobs = Promise.resolve();
scope.addEventListener("message", ({ data }) => {
  if (data.action === "init") {
    const starting = (ready ??= init({ module_or_path: data.module }));
    // Lets the pool learn what replacing a worker costs. A failure is never cached
    // and is reported, so the pool replaces this worker instead of feeding it jobs.
    void starting.then(() => scope.postMessage({ id: 0, ready: true }), (error) => {
      if (ready === starting) ready = null;
      scope.postMessage({ id: 0, initError: String(error) });
    });
    return;
  }
  jobs = jobs.then(async () => {
    try {
      const starting = (ready ??= compileEngine().then((module) =>
        init({ module_or_path: module }),
      ));
      try {
        await starting;
      } catch (error) {
        if (ready === starting) ready = null;
        scope.postMessage({ id: 0, initError: String(error) });
        return;
      }
      let result: unknown;
      let elapsed: number | undefined;
      const transfer: Transferable[] = [];
      if (data.action === "prepare") {
        const serialized = engine(JSON.stringify(data.request));
        // Expanding a small source into a huge list can exceed the JSON input
        // budget when re-imported as a prepared plan. Preserve the original
        // scene path for those documents instead of rejecting valid graphs.
        if (new TextEncoder().encode(serialized).byteLength > 3 * 1024 * 1024) {
          cached?.session.free();
          cached = null;
          result = { plan: { fallback: true } };
        } else {
          const plan = JSON.parse(serialized);
          let delta: { base: string; json: string } | undefined;
          if (plan.fallback) {
            cached?.session.free();
            cached = null;
          } else if (cached) {
            // The plan this worker held becomes the new one, and what changed
            // between them lets other workers holding it skip the whole plan.
            const base = cached.key;
            try {
              const json = (cached.session as unknown as { replace(plan: string): string }).replace(serialized);
              cached.key = data.key;
              if (json) delta = { base, json };
            } catch {
              install(data.key, serialized);
            }
          } else install(data.key, serialized);
          // The text this worker already produced goes back with the plan, so later samples need not serialize it.
          result = { plan, delta, json: plan.fallback ? undefined : serialized };
        }
      } else if (data.action === "sample") {
        // The plan arrives as the text the main thread already holds when it can, so it is not serialized again here.
        if (data.preparedJson !== undefined) install(data.key, data.preparedJson);
        else if (data.prepared) install(data.key, JSON.stringify(data.prepared));
        else if (data.delta && cached && cached.key === data.delta.base) {
          try {
            (cached.session as unknown as { apply_delta(delta: string): void }).apply_delta(data.delta.json);
            cached.key = data.key;
          } catch (error) {
            // A failed delta leaves the plan unusable.
            cached.session.free();
            cached = null;
            throw error;
          }
        }
        if (!cached || cached.key !== data.key)
          throw new Error("Prepared document is no longer available");
        const v = data.viewport as {
          x_min: number;
          x_max: number;
          y_min: number;
          y_max: number;
        };
        // Geometry leaves WASM as flat buffers; only the rest is JSON.
        const began = performance.now();
        const packed = cached.session.sample_packed(
          JSON.stringify(data.ids),
          v.x_min,
          v.x_max,
          v.y_min,
          v.y_max,
          JSON.stringify(data.options ?? {}),
        );
        elapsed = performance.now() - began;
        try {
          result = JSON.parse(packed.json());
          attachGeometry(result as { rows: unknown[] }, JSON.parse(packed.layout()), packed.take_f64(), packed.take_f32(), transfer);
        } finally {
          packed.free();
        }
      } else result = call(data.request);
      // Parse JSON on a calculation worker, keeping the UI out of that work,
      // and move point data as buffers rather than cloning each record.
      compactSurfaces(result, transfer);
      scope.postMessage({ id: data.id, result: pack(result, transfer), elapsed, held: cached?.key ?? null }, transfer);
    } catch (error) {
      if (error instanceof WebAssembly.RuntimeError) {
        // A panic aborts the instance. Say why before the pool discards this worker.
        try { const panic = last_panic(); if (panic) scope.postMessage({ id: 0, panic }); } catch { /* the instance is gone */ }
        throw error;
      }
      scope.postMessage({ id: data.id, error: String(error), held: cached?.key ?? null });
    }
  });
  void jobs.catch((error) => {
    setTimeout(() => {
      throw error;
    }, 0);
  });
});
