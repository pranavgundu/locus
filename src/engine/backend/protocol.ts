import type { SceneRow } from "../../lib/types";

export type EngineRequest = { operation: string; [key: string]: unknown };
export type WorkerMessage =
  | { action: "execute"; request: EngineRequest }
  | { action: "prepare"; key: string; request: EngineRequest }
  | {
      action: "sample";
      key: string;
      prepared: unknown;
      /** `prepared` as JSON text; sent to a worker in its place so it need not serialize the plan again. */
      preparedJson?: string;
      /** What turns the plan of key `base` into this one; sent instead of `prepared` to a worker holding `base`. */
      delta?: PlanDelta;
      ids: string[];
      viewport: unknown;
      options?: unknown;
    };

/** A `PreparedDelta` (Rust `scene.rs`) as JSON text, with the worker plan key it applies to. */
export type PlanDelta = { base: string; json: string };

/** What a worker's `prepare` job answers: the plan, and the change from the plan it held before. */
export type PrepareResult = { plan: PreparedScene | { fallback: true }; delta?: PlanDelta; json?: string };

export type PreparedScene = {
  rows: SceneRow[];
  graphs: { id: string; kind: { type: string } }[];
  context: unknown;
  fallback?: boolean;
  /** Per graph id, a digest of everything its geometry depends on besides viewport and options. */
  fingerprints?: Record<string, string>;
};

/** `ready` acknowledges `init` once the module is instantiated (no job id). */
export type WorkerResponse = {
  id: number; result?: unknown; error?: string; ready?: true;
  /** The module failed to initialise; the pool replaces this worker. */
  initError?: string;
  /** The engine panicked: its message, sent just before the worker fails and is replaced. */
  panic?: string;
  /** Milliseconds a sample job spent in the engine (excluding installing the plan). */
  elapsed?: number;
  /** The plan key the worker holds after the job (`null` for none), whatever the job asked for. */
  held?: string | null;
};
