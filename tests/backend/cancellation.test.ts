import { expect, spyOn, test } from "bun:test";
import { engine } from "../../src/engine/backend";
import { browserMatrix } from "../../src/engine/backend/matrix";
import { pool } from "../../src/engine/backend/runtime";

test("both browser matrix routes pass the active abort signal to workers", async () => {
  const size = 100;
  const matrix = Array.from({ length: size }, () => Array<number>(size).fill(0));
  for (const request of [
    { operation: "matrix", matrix: [[1]], action: { type: "transpose" } },
    { operation: "matrix", matrix, action: { type: "multiply", other: matrix } },
  ]) {
    const controller = new AbortController();
    const run = spyOn(pool, "run").mockImplementation((_job, _concurrency, signal) =>
      new Promise((_resolve, reject) => {
        signal?.addEventListener("abort", () => reject(signal.reason), { once: true });
      }),
    );
    try {
      const result = browserMatrix(request, controller.signal);
      expect(run.mock.calls.length).toBeGreaterThan(0);
      expect(run.mock.calls.every(([, , signal]) => signal === controller.signal)).toBe(true);
      controller.abort();
      await expect(result).rejects.toMatchObject({ name: "AbortError" });
    } finally {
      run.mockRestore();
    }
  }
});

/** What the desktop host sends back (crates/core/src/api/packed.rs): four little-endian u32
 * (JSON bytes, layout bytes, f64 count, f32 count), the JSON, the layout, padding to a multiple of 8,
 * then the number buffers. A plain JSON answer is a frame with no layout and no buffers. */
function nativeFrame(value: unknown): ArrayBuffer {
  const json = new TextEncoder().encode(JSON.stringify(value));
  const size = Math.ceil((16 + json.length) / 8) * 8;
  const buffer = new ArrayBuffer(size);
  new DataView(buffer).setUint32(0, json.length, true);
  new Uint8Array(buffer, 16, json.length).set(json);
  return buffer;
}

test("native abort releases the caller and tells Tauri which request to cancel", async () => {
  const invocations: { command: string; requestId?: string }[] = [];
  let finishObsolete!: (reason: Error) => void;
  const obsolete = new Promise((_resolve, reject) => { finishObsolete = reject; });
  const savedTauri = Object.getOwnPropertyDescriptor(globalThis, "isTauri");
  const savedWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "isTauri", { configurable: true, value: true });
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      __TAURI_INTERNALS__: {
        invoke(command: string, args: { requestId?: string }) {
          invocations.push({ command, requestId: args.requestId });
          return invocations.length === 1 ? obsolete : Promise.resolve(nativeFrame({ value: 2 }));
        },
      },
    },
  });
  try {
    const controller = new AbortController();
    const request = engine({ operation: "scene" }, controller.signal);
    controller.abort();
    await expect(request).rejects.toMatchObject({ name: "AbortError" });
    expect(invocations[0]?.requestId).toBeTruthy();
    expect(invocations[1]).toEqual({ command: "cancel_engine", requestId: invocations[0]?.requestId });
    expect(await engine({ operation: "evaluate", source: "1+1" })).toEqual({ value: 2 });
    finishObsolete(new Error("obsolete native error"));
    await Promise.resolve();
  } finally {
    if (savedTauri) Object.defineProperty(globalThis, "isTauri", savedTauri);
    else Reflect.deleteProperty(globalThis, "isTauri");
    if (savedWindow) Object.defineProperty(globalThis, "window", savedWindow);
    else Reflect.deleteProperty(globalThis, "window");
  }
});
