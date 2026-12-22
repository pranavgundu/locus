import { invoke, isTauri } from "@tauri-apps/api/core";
import { loadWasm } from "./wasm";
import { pool } from "./runtime";
import { browserPrepare, browserScene, browserSample } from "./scenes";
import { browserMatrix } from "./matrix";
import type { EngineRequest } from "./protocol";
import { stringifyRequest } from "./plans";
import { compactSurfaces } from "../mesh";
import { attachGeometry, decodeFrame } from "./geometry";
import { unpack } from "./transfer";

/** Begin loading the browser engine during page startup (no-op on desktop). */
export function warmEngine() {
  if (isTauri() || typeof Worker === "undefined") return;
  pool.warm();
}

/** The browser engine has not started yet: it is still being downloaded, or that failed. */
export const engineLoading = () => !isTauri() && typeof Worker !== "undefined" && pool.startupCost === null;

let nativeSequence = 0;
const nativeSession = Math.random().toString(36).slice(2);

/** The desktop host answers every request with one binary frame (crates/core/src/api/packed.rs):
 * the JSON text, plus for scenes the geometry as raw number buffers. Rebuilds what the JSON route
 * gave: the buffers become the packed record form `attachGeometry` makes, and `unpack` expands
 * those to the same `{x, y}` records. */
export function parseNativeFrame<T>(buffer: ArrayBuffer): T {
  const frame = decodeFrame(buffer);
  const result = JSON.parse(frame.json);
  if (!frame.layout) return result;
  attachGeometry(result, JSON.parse(frame.layout), frame.f64, frame.f32, []);
  return unpack(result) as T;
}

function invokeNative<T>(request: EngineRequest, signal?: AbortSignal): Promise<T> {
  const payload = stringifyRequest(request);
  const call = (args: Record<string, unknown>) => invoke<ArrayBuffer>("engine", args).then((b) => parseNativeFrame<T>(b));
  if (!signal) return call({ request: payload });
  const requestId = `${nativeSession}:${++nativeSequence}`;
  const work = call({ request: payload, requestId });
  return new Promise((resolve, reject) => {
    const cancel = () => {
      reject(signal.reason);
      void invoke("cancel_engine", { requestId }).catch(() => {});
    };
    signal.addEventListener("abort", cancel, { once: true });
    // Observe the original IPC promise even after abort so a late rejection is handled.
    work.then(resolve, reject).finally(() => signal.removeEventListener("abort", cancel));
    if (signal.aborted) cancel();
  });
}

export async function engine<T = unknown>(
  request: EngineRequest,
  signal?: AbortSignal,
): Promise<T> {
  signal?.throwIfAborted();
  // Workers hand surfaces over as meshes already; the direct paths convert here.
  if (isTauri()) {
    const output = await invokeNative<T>(request, signal);
    return compactSurfaces(output) as T;
  }
  if (typeof Worker === "undefined") {
    const wasm = await loadWasm();
    signal?.throwIfAborted();
    return compactSurfaces(JSON.parse(wasm.engine(JSON.stringify(request)))) as T;
  }
  if (request.operation === "scene")
    return (await browserScene(request, signal)) as T;
  if (request.operation === "prepare_scene")
    return (await browserPrepare(request.document, Boolean(request.latex)).result) as T;
  if (request.operation === "sample_scene")
    return (await browserSample(request, signal)) as T;
  if (request.operation === "matrix")
    return (await browserMatrix(request, signal)) as T;
  // A request someone is waiting on (an action, a ticker step, a conversion) may take
  // one worker beside those sampling the scene, rather than queue behind a long sample.
  return pool.run<T>({ action: "execute", request }, 2, signal, request.operation === "refine_key_points");
}
