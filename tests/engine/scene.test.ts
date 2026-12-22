import { afterAll, expect, spyOn, test } from "bun:test";
import * as backend from "../../src/engine/backend";
import { refinementConcurrency, workerLimit } from "../../src/engine/backend/scheduling";

/** Lets the zoom-settle timer (shortened to the minimum) fire, in place of a real sleep. */
const settled = () => new Promise(resolve => setTimeout(resolve, 0));

const requests: { request: any; signal?: AbortSignal; resolve: (value: any) => void }[] = [];
const stub = spyOn(backend, "engine").mockImplementation((request, signal) =>
  new Promise(resolve => requests.push({ request, signal, resolve })));
afterAll(() => stub.mockRestore());
const { startSceneSync, stopScene, sceneTiming, useScene, refineKeyPoints, sampleKeyPointGeometry } = await import("../../src/engine/scene");
const { useGraph } = await import("../../src/state/store");
const { expression } = await import("../../src/state/model");

test("a pan during sampling queues geometry for the latest viewport", async () => {
  const original = useGraph.getState(), originalRAF = globalThis.requestAnimationFrame;
  const frames: FrameRequestCallback[] = [];
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const drawFrame = () => { for (const callback of frames.splice(0)) callback(0); };
  const tick = async () => { await Promise.resolve(); await Promise.resolve(); };
  useGraph.setState({ mode: "2d", view: { xMin: -10, xMax: 10, yMin: -10, yMax: 10 } });
  useScene.setState({ result: null, busy: false, failure: null });
  const stop = startSceneSync();
  try {
    drawFrame(); requests[0].resolve({ rows: [] }); await tick();
    useGraph.getState().setView({ xMin: -20, xMax: 0, yMin: -10, yMax: 10 });
    drawFrame(); expect(requests).toHaveLength(2);
    useGraph.getState().setView({ xMin: -5, xMax: 15, yMin: -10, yMax: 10 });
    // The pending sample is not cancelled by the pan: one that keeps being
    // restarted never lands during a long pan. The loop resamples after it.
    expect(frames).toHaveLength(0);
    expect(requests[1].signal?.aborted).toBe(false);
    requests[1].resolve({ rows: [] }); await tick();
    expect(requests).toHaveLength(3);
    expect(requests[2].request.viewport).toMatchObject({ x_min: -10, x_max: 20 });
    requests[2].resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.bounds.x_max).toBe(20);
    expect(useScene.getState().busy).toBe(false);
    // Small pans reuse the geometry already in the padded sampled window.
    useGraph.getState().setView({ xMin: -4, xMax: 16, yMin: -10, yMax: 10 });
    expect(frames).toHaveLength(0);
    expect(requests).toHaveLength(3);
  } finally {
    stop(); useGraph.setState(original); globalThis.requestAnimationFrame = originalRAF;
  }
});



test("3d zoom samples a power-of-two tier during the gesture and the exact cube once settled", async () => {
  const original = useGraph.getState(), originalRAF = globalThis.requestAnimationFrame;
  const frames: FrameRequestCallback[] = [];
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const drawFrame = () => { for (const callback of frames.splice(0)) callback(0); };
  const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
  const base = requests.length;
  useGraph.setState({ mode: "3d", camera: { azimuth: 0, elevation: 0.5, zoom: 1 } });
  useScene.setState({ result: null, busy: false, failure: null });
  sceneTiming.zoomSettleMs = 0;
  const stop = startSceneSync();
  try {
    drawFrame(); requests[base].resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.bounds.x_max).toBe(5);
    // Zooming in past the sampled cube's tier samples the smaller tier at once, at reduced density.
    useGraph.getState().setCamera({ azimuth: 0, elevation: 0.5, zoom: 1.25 });
    drawFrame(); await tick();
    expect(requests).toHaveLength(base + 2);
    expect(requests[base + 1].request.viewport.x_max).toBe(4);
    expect(requests[base + 1].signal?.aborted).toBe(false);
    // Further steps inside the tier neither cancel it nor queue more work.
    for (let i = 1; i <= 15; i++) useGraph.getState().setCamera({ azimuth: 0, elevation: 0.5, zoom: 1.25 + i / 20 });
    expect(frames).toHaveLength(0);
    expect(requests).toHaveLength(base + 2);
    requests[base + 1].resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.bounds.x_max).toBe(4);
    expect(useScene.getState().result?.live).toBe(true);
    expect(requests).toHaveLength(base + 2);
    // Once the zoom is still, the exact cube is sampled at full density.
    await settled(); drawFrame(); await tick();
    expect(requests).toHaveLength(base + 3);
    expect(requests[base + 2].request.viewport.x_max).toBe(2.5);
    expect(requests[base + 2].request.options.samples).toBeGreaterThan(requests[base + 1].request.options.samples);
    requests[base + 2].resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.bounds.x_max).toBe(2.5);
    expect(useScene.getState().result?.live).toBeFalsy();
    expect(useScene.getState().busy).toBe(false);
  } finally {
    sceneTiming.zoomSettleMs = 120; stop(); useGraph.setState(original); globalThis.requestAnimationFrame = originalRAF;
  }
});

test("a continuous 3d zoom within one tier reuses the sample on screen", async () => {
  const original = useGraph.getState(), originalRAF = globalThis.requestAnimationFrame;
  const frames: FrameRequestCallback[] = [];
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const drawFrame = () => { for (const callback of frames.splice(0)) callback(0); };
  const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
  let resolved = requests.length;
  useGraph.setState({ mode: "3d", rows: [], camera: { azimuth: 0, elevation: 0.5, zoom: 0.9 } });
  useScene.setState({ result: null, busy: false, failure: null });
  await tick();
  sceneTiming.zoomSettleMs = 0;
  const stop = startSceneSync();
  try {
    drawFrame(); requests[resolved++].resolve({ rows: [] }); await tick();
    for (let i = 1; i <= 7; i++) {
      useGraph.getState().setCamera({ azimuth: 0, elevation: 0.5, zoom: 0.9 + i / 100 });
      drawFrame(); await tick();
    }
    // Zooming in from the exact cube keeps it covering: no request during the gesture.
    expect(requests).toHaveLength(resolved);
    await settled(); drawFrame(); await tick();
    expect(requests).toHaveLength(resolved + 1);
    requests[resolved++].resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.bounds.x_max).toBeCloseTo(5 / 0.97);
  } finally {
    sceneTiming.zoomSettleMs = 120; stop(); useGraph.setState(original); globalThis.requestAnimationFrame = originalRAF;
  }
});

test("a new viewport starts before stale refinement finishes and cached views need no calculation", async () => {
  const original = useGraph.getState(), originalRAF = globalThis.requestAnimationFrame;
  const frames: FrameRequestCallback[] = [];
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const drawFrame = () => { for (const callback of frames.splice(0)) callback(0); };
  const tick = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
  const base = requests.length;
  // Refinement's tile concurrency follows the core count; pin it so the test does not.
  const cores = 5, inFlight = refinementConcurrency(workerLimit(cores));
  const ownCores = Object.getOwnPropertyDescriptor(navigator, "hardwareConcurrency");
  Object.defineProperty(navigator, "hardwareConcurrency", { value: cores, configurable: true });
  const graph = { id: "g", quality: "partial", segments: [], contours: [[{ x: -10, y: 0 }, { x: 10, y: 0 }]], points: [],
    styled_contours: [], connected_paths: [], polygons: [], inequality_mesh: [], polygon_mesh: [], boundary_style: null, data_plot: null };
  const row = { id: "g", graph, error: null, value: null, missing: [] };
  useGraph.setState({ mode: "2d", rows: [{ id: "g", kind: "expression", latex: "x^2+y^2=1", color: "oxblood", hidden: false,
    lineStyle: "solid", lineWidth: 2.5, opacity: 1 }], view: { xMin: -10, xMax: 10, yMin: -10, yMax: 10 } });
  useScene.setState({ result: null, busy: false, failure: null });
  const stop = startSceneSync();
  try {
    drawFrame(); requests[base].resolve({ rows: [row] }); await tick();
    expect(requests[base + 1].request.operation).toBe("prepare_scene");
    requests[base + 1].resolve({ rows: [row], graphs: [{ id: "g", kind: { type: "implicit" } }], context: {} }); await tick();
    const stale = requests.slice(base + 2);
    expect(stale).toHaveLength(inFlight);
    const newView = { xMin: -30, xMax: -10, yMin: -10, yMax: 10 };
    useGraph.getState().setView(newView); drawFrame(); await tick();
    expect(stale.every(request => request.signal?.aborted)).toBe(true);
    expect(requests).toHaveLength(base + 2 + inFlight + 1); // The old tile samples are still unresolved; one new scene request.
    requests.at(-1)!.resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.bounds.x_min).toBe(-35);
    for (const request of stale) request.resolve({ rows: [row] }); await tick();
    expect(useScene.getState().result?.bounds.x_min).toBe(-35); // Stale publication cannot overwrite it.
    useGraph.getState().setView({ ...newView, xMin: -60, xMax: -40 }); drawFrame(); await tick();
    requests.at(-1)!.resolve({ rows: [] }); await tick();
    const calls = requests.length;
    useGraph.getState().setView(newView); drawFrame(); await tick();
    expect(requests).toHaveLength(calls);
    expect(useScene.getState().result?.bounds.x_min).toBe(-35);
    expect(useScene.getState().busy).toBe(false);
  } finally {
    stop(); useGraph.setState(original); globalThis.requestAnimationFrame = originalRAF;
    if (ownCores) Object.defineProperty(navigator, "hardwareConcurrency", ownCores); else delete (navigator as unknown as Record<string, unknown>).hardwareConcurrency;
  }
});

for (const playing of [false, true]) test(`slow ${playing ? "animation" : "manual slider"} samples finish and skip to the latest parameter without cancellation`, async () => {
  const original = useGraph.getState(), originalRAF = globalThis.requestAnimationFrame;
  const frames: FrameRequestCallback[] = [];
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const drawFrame = () => { for (const callback of frames.splice(0)) callback(0); };
  const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
  const base = requests.length;
  const row = { id: `animated-${playing}`, kind: "expression" as const, latex: "a=100", color: "ink" as const, hidden: false, lineStyle: "solid" as const, lineWidth: 2, opacity: 1, playing };
  useGraph.setState({ rows: [row], mode: "2d", view: { xMin: -1, xMax: 1, yMin: -1, yMax: 1 } });
  useScene.setState({ result: null, busy: false, failure: null });
  const stop = startSceneSync();
  try {
    drawFrame(); expect(requests.length).toBe(base + 1);
    for (let i = 1; i <= 60; i++) {
      if (playing) useGraph.setState({ rows: [{ ...row, latex: `a=${100 + i / 10}` }] });
      else useGraph.getState().updateRow(row.id, { latex: `a=${100 + i / 10}` }, `slide:${row.id}`);
      drawFrame();
    }
    expect(requests[base].signal?.aborted).toBe(false);
    expect(requests.length).toBe(base + 1);
    requests[base].resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.doc.expressions[0].source).toBe("a=100");
    expect(requests.length).toBe(base + 2);
    expect(requests[base + 1].request.document.expressions[0].source).toBe("a=106");
    // A structural edit still cancels promptly, even during slider motion.
    useGraph.getState().updateRow(row.id, { playing: !playing, latex: "a=107" });
    expect(requests[base + 1].signal?.aborted).toBe(true);
    drawFrame(); requests[base + 1].resolve({ rows: [] }); await tick();
    expect(requests.length).toBe(base + 3);
    requests[base + 2].resolve({ rows: [] }); await tick();
    expect(useScene.getState().result?.doc.expressions[0].source).toBe("a=107");
    expect(useScene.getState().busy).toBe(false);
  } finally { stop(); useGraph.setState(original); globalThis.requestAnimationFrame = originalRAF; }
});

test("parameter motion samples a cheaper preview, then one full-density pass once still", async () => {
  const original = useGraph.getState(), originalRAF = globalThis.requestAnimationFrame;
  const frames: FrameRequestCallback[] = [];
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const drawFrame = () => { for (const callback of frames.splice(0)) callback(0); };
  const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
  const base = requests.length;
  const row = { id: "preview-a", kind: "expression" as const, latex: "a=1", color: "ink" as const, hidden: false, lineStyle: "solid" as const, lineWidth: 2, opacity: 1 };
  useGraph.setState({ rows: [row], mode: "2d", view: { xMin: -1, xMax: 1, yMin: -1, yMax: 1 } });
  useScene.setState({ result: null, busy: false, failure: null });
  const stop = startSceneSync();
  try {
    drawFrame(); requests[base].resolve({ rows: [] }); await tick();
    const full = requests[base].request.options.samples;
    useGraph.getState().updateRow(row.id, { latex: "a=2" }, `slide:${row.id}`); drawFrame(); await tick();
    expect(requests[base + 1].request.options.samples).toBeLessThan(full);
    requests[base + 1].resolve({ rows: [] }); await tick();
    expect(useScene.getState().busy).toBe(true); // a preview is not the final graph
    await new Promise(resolve => setTimeout(resolve, 260)); drawFrame(); await tick();
    expect(requests).toHaveLength(base + 3);
    expect(requests[base + 2].request.options.samples).toBe(full);
    expect(requests[base + 2].request.document.expressions[0].source).toBe("a=2");
    requests[base + 2].resolve({ rows: [] }); await tick();
    expect(useScene.getState().busy).toBe(false);
  } finally { stop(); useGraph.setState(original); globalThis.requestAnimationFrame = originalRAF; }
});

test("cached document key points rebuild an evicted preparation instead of staying coarse", async () => {
  const original = useScene.getState();
  const document = { expressions: [{ id: "cached-points", source: "y=x^2-2" }] }, key = JSON.stringify(document);
  const base = requests.length;
  const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
  useScene.setState({ result: { rows: new Map(), mode: "2d", seq: 0, documentKey: key,
    bounds: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 },
    doc: { expressions: document.expressions, styles: new Map(), regressions: {}, shades: [], colors: {} } } });
  try {
    const pending = refineKeyPoints(key, [{ kind: "root", graph: "cached-points", x: 1.4, window: 0.1 }]);
    await tick(); expect(requests[base].request.operation).toBe("prepare_scene");
    const prepared = { rows: [{ id: "cached-points" }, { id: "other" }], graphs: [{ id: "cached-points", kind: { type: "function" } }, { id: "other", kind: { type: "implicit" } }], context: {} };
    requests[base].resolve(prepared); await tick();
    expect(requests[base + 1].request.operation).toBe("refine_key_points");
    requests[base + 1].resolve([{ x: Math.SQRT2, y: 0 }]);
    expect(await pending).toEqual([{ x: Math.SQRT2, y: 0 }]);
    const sampling = sampleKeyPointGeometry(key, ["cached-points"], { x_min: -5, x_max: 5, y_min: -5, y_max: 5 });
    await tick(); const request = requests[base + 2].request;
    expect(request.priority).toBe("interactive");
    // The whole plan travels with the selection, so workers keep one installed document.
    expect(request.prepared).toBe(prepared);
    expect(request.ids).toEqual(["cached-points"]);
    expect(request.options.prefer_implicit_shader).toBe(false);
    requests[base + 2].resolve({ rows: [] }); expect(await sampling).toEqual([]);
  } finally { useScene.setState(original); }
});

test("Stop is not undone by a change that arrived while the sample was running", async () => {
  const original = useGraph.getState(), originalRAF = globalThis.requestAnimationFrame;
  const frames: FrameRequestCallback[] = [];
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const drawFrame = () => { for (const callback of frames.splice(0)) callback(0); };
  const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
  const base = requests.length;
  useGraph.setState({ mode: "2d", view: { xMin: -10, xMax: 10, yMin: -10, yMax: 10 }, rows: [expression("a=1", "ink")] });
  useScene.setState({ result: null, busy: false, failure: null, stopped: false });
  const stop = startSceneSync();
  try {
    drawFrame();
    const rows = useGraph.getState().rows;
    useGraph.setState({ rows: rows.map(r => ({ ...r, latex: "a=2" })) });
    stopScene();
    requests[base].resolve({ rows: [] }); await tick(); drawFrame(); await tick();
    expect(requests).toHaveLength(base + 1);
    expect(useScene.getState()).toMatchObject({ busy: false, stopped: true });
    // A later change draws again.
    useGraph.setState({ rows: rows.map(r => ({ ...r, latex: "a=3" })) });
    drawFrame(); await tick();
    expect(requests).toHaveLength(base + 2);
    requests[base + 1].resolve({ rows: [] }); await tick();
  } finally {
    stop(); useGraph.setState(original); globalThis.requestAnimationFrame = originalRAF;
  }
});
