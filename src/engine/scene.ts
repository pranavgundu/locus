import { create } from "zustand";
import { engine } from "./backend";
import type { GraphOutput, SceneRow } from "../lib/types";
import { useGraph } from "../state/store";
import type { Row, View2D } from "../state/model";
import { buildDocument, type BuiltDocument, type EngineExpression, type EngineRegression, withConditions } from "./document";

import { needsSampling, tierHalf, sampleHalf, cubeNeedsSample, lodScale, type Bounds } from "./viewport";
import { needsRefinement, refineScene, TileStore } from "./refinement";

// Finished refinement tiles outlive a single plan, so edits that leave a row alone reuse its tiles.
const tileStore = new TileStore();
import { numericValuesChanged } from "../state/sliders";
import { SceneCache } from "./cache";
import { paintVertices } from "./colors";
import { measure } from "./backend/buffers";
import { panTilesEnabled, levelFor, coverTiles, orderTiles, tileBounds, tileKey, tileSamples, unionBounds, clipRows, composeRows, TileRows } from "./tiles";
export { PAN_TILES } from "./tiles";
export type { Bounds } from "./viewport";
export { tierHalf };

export type SceneResult = {
  rows: Map<string, SceneRow>;
  doc: BuiltDocument;
  /** Window the geometry was sampled for; the renderer keeps drawing it while a new one is computed. */
  bounds: Bounds;
  mode: "2d" | "3d";
  seq: number;
  /** Internal cache key for deciding whether stale geometry can be used as a visual warm start. */
  documentKey?: string;
  /** Sampled during a live 3D zoom (tier cube, reduced density); a settled pass must replace it. */
  live?: boolean;
  /** Composed from world-aligned pan tiles; an exact pass on the padded view follows when the pan stops. */
  interim?: boolean;
};

/** Half-size of the cube a 3D result was sampled on. */
export const resultHalf = (bounds: Bounds) => Math.max(Math.abs(bounds.x_min), Math.abs(bounds.x_max));

export const useScene = create<{ result: SceneResult | null; busy: boolean; failure: string | null; since: number | null; stopped: boolean }>(() => ({
  result: null, busy: false, failure: null, since: null, stopped: false,
}));
// `since` is when the current stretch of work began, for the slow-graph notice (slow.ts); every pass restarts it.
useScene.subscribe((s, p) => {
  if (s.busy && !p.busy) useScene.setState({ since: performance.now(), stopped: false });
  else if (!s.busy && p.busy && s.since !== null) useScene.setState({ since: null });
});

/** The user's Stop: abandon the calculation in flight and keep drawing the last finished picture. */
export function stopScene() {
  clearSamplingTimers(); clearTimeout(finalPass); finalPass = undefined;
  ++seq;
  active?.abort();
  useScene.setState({ busy: false, stopped: true });
}

/** Half-size of the 3D cube, in world units. */
export const cubeHalf = (zoom: number) => 5 / zoom;

/** Sampling covers a margin around the view so panning reveals geometry that is already there. */
function padded(v: View2D): Bounds {
  const px = (v.xMax - v.xMin) * 0.25, py = (v.yMax - v.yMin) * 0.25;
  return { x_min: v.xMin - px, x_max: v.xMax + px, y_min: v.yMin - py, y_max: v.yMax + py };
}

/** Sampling density scales with the window so fast oscillation (sin 50x) resolves on wide screens. */
const sampling = () => {
  const px = typeof window === "undefined" ? 1600 : window.innerWidth * (window.devicePixelRatio || 1);
  return { prefer_implicit_shader: shadersAvailable, samples: Math.round(Math.min(6000, Math.max(2400, px * 1.6))), discontinuity_threshold: 8, contour_resolution: 300, implicit_surface_resolution: 32 };
};

let shadersAvailable = true;
/** Driver compilation failures automatically restore numerical contour rendering. */
export function disableExpressionShaders() {
  if (!shadersAvailable) return;
  shadersAvailable = false;
  requestScene();
}

let running = false, dirty = false, seq = 0, retriedAfterThrow = false;
/** While a parameter (slider drag, playback, key repeat) keeps changing, sample a
 * cheaper preview and finish with one full-density pass once it is still. "Still"
 * means three of its own update intervals without a change, so a 120 Hz drag
 * finishes sooner than key repeat; bounded by a few frames and a slow key repeat. */
const PARAMETER_STILL_MIN_MS = 50, PARAMETER_STILL_MAX_MS = 200;
const PREVIEW_DENSITY = 0.25;
let parameterChangedAt = -Infinity, parameterMotion = false, parameterStillMs = PARAMETER_STILL_MAX_MS;
/** Contour lattice of the first 2D pass. Slider previews skip tile refinement, so
 * a coarse lattice is what a drag shows (regions with chipped corners, chords for
 * curved edges). It grows to the finest lattice whose preview still fits the
 * parameter's own update interval, measured on each preview; never past the
 * finest a refinement tile uses, never below the default. */
const CONTOUR_FIRST = 32, CONTOUR_TILE_MAX = 100;
let firstContour = CONTOUR_FIRST;
let finalPass: ReturnType<typeof setTimeout> | undefined;
let active: AbortController | null = null;
const cache = new SceneCache<SceneResult>();
// Interim pan tiles (see tiles.ts). `panning` is true from a pan until the settle timer fires.
const tileRows = new TileRows();
let panning = false, tileLevel: number | undefined, panDirection = { x: 0, y: 0 };
let panSettleTimer: ReturnType<typeof setTimeout> | undefined;
/** Quiet time after the last pan movement before the exact padded-view pass runs. */
const PAN_SETTLE_MS = 160;
type Prepared = Parameters<typeof refineScene>[0]["prepared"] & { fallback?: boolean };
let preparation: { key: string; result: Promise<Prepared> } | null = null;
function prepare(key: string, document: unknown) {
  if (preparation?.key !== key) {
    const result = engine<Prepared>({ operation: "prepare_scene", latex: true, document });
    preparation = { key, result };
    void result.catch(() => { if (preparation?.result === result) preparation = null; });
  }
  return preparation.result;
}

/** The parsed document behind the newest documentKey, so key-point work need not JSON.parse it back. */
let latestDocument: { key: string; document: unknown } | null = null;

/** False while the 3D zoom is moving; set again a moment after the last change. */
let cameraSettled = true, zoomSettleTimer: ReturnType<typeof setTimeout> | undefined;
/** Quiet time after the last 3D camera change before the exact cube is sampled; tests shorten it. */
export const sceneTiming = { zoomSettleMs: 120 };

/** Graphs whose own style needs CPU geometry (dashes or a color field), so the GPU implicit path is unusable for them. */
export function cpuOnlyGraphIds(styles: Map<string, { lineStyle?: string; colorField?: unknown }>) {
  return [...styles].filter(([, style]) => style.lineStyle !== "solid" || !!style.colorField).map(([id]) => id);
}

/** Graphs whose boundary lines are hidden: their fill needs no stroke, so the engine may take a strict relation or a jump field to the GPU. */
export function hiddenLineGraphIds(styles: Map<string, { hideLines?: boolean }>) {
  return [...styles].filter(([, style]) => !!style.hideLines).map(([id]) => id);
}

export type KeyPointQuery = { kind: "root" | "minimum" | "maximum" | "leftmost" | "rightmost" | "y_intercept" | "intersection" | "trace"; graph: string; other?: string; x: number; y?: number; window: number; window_y?: number };

/** Restore the document plan used to confirm sampled key-point candidates.
 * A null refinement is unconfirmed, not an exact point on the equation. */
async function keyPointPreparation(documentKey: string) {
  if (!documentKey) return null;
  if (preparation?.key === documentKey) return preparation.result;
  // A geometry cache hit can restore a document whose preparation was evicted.
  // Recreate its plan instead of silently leaving all point coordinates coarse.
  if (useScene.getState().result?.documentKey !== documentKey) return null;
  // latestDocument holds the scene path's request, warm starts included, so both paths prepare identically.
  return prepare(documentKey, latestDocument?.key === documentKey ? latestDocument.document : JSON.parse(documentKey));
}

export async function refineKeyPoints(documentKey: string, points: KeyPointQuery[], signal?: AbortSignal) {
  if (!points.length) return null;
  const prepared = await keyPointPreparation(documentKey);
  if (!prepared || prepared.fallback) return null;
  return engine<({ x: number; y: number } | null)[]>({ operation: "refine_key_points", prepared, points }, signal);
}

/** Selected-curve features get numerical geometry independently of the coarse
 * shader preview and the rest of the scene's progressive tile queue. */
export async function sampleKeyPointGeometry(documentKey: string, ids: string[], viewport: Bounds, signal?: AbortSignal, log?: { x: boolean; y: boolean }) {
  const prepared = await keyPointPreparation(documentKey);
  if (!prepared || prepared.fallback) return [];
  // The whole plan plus the selected ids: workers already holding this document reuse it.
  const out = await engine<{ rows: SceneRow[] }>({ operation: "sample_scene", priority: "interactive", prepared, ids,
    viewport, options: { samples: 1600, contour_resolution: 100, prefer_implicit_shader: false, log_x: !!log?.x, log_y: !!log?.y } }, signal);
  return out.rows.map(row => ({ ...row, featureKind: prepared.graphs.find(g => g.id === row.id)?.kind.type }));
}

/** Delivers only the newest offered value, at most once per animation frame. */
function latestPerFrame<T>(deliver: (value: T) => void) {
  let pending: { value: T } | null = null, frame = 0;
  const flush = () => {
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
    if (!pending) return;
    const { value } = pending;
    pending = null;
    deliver(value);
  };
  return {
    offer(value: T) {
      pending = { value };
      if (!frame) frame = typeof requestAnimationFrame === "undefined" ? 0 : requestAnimationFrame(() => { frame = 0; flush(); });
      if (!frame) flush();
    },
    flush,
  };
}

/** Moves the engine's per-vertex colors onto the points they belong to. */
function paintScene(rows: SceneRow[]): void;
function paintScene(rows: SceneRow[], wrap: true): { rows: SceneRow[] };
function paintScene(rows: SceneRow[], wrap?: boolean) {
  const t = performance.now();
  for (const row of rows) paintVertices(row.graph);
  measure("locus:paintVertices", t, 0, 0);
  return wrap ? { rows } : undefined;
}

function geometryWeight(g: GraphOutput | null | undefined) {
  if (!g) return 0;
  return (g.implicit_shader ? 10_000 : 0)
    + g.segments.reduce((n, p) => n + p.length, 0)
    + g.contours.reduce((n, p) => n + p.length, 0)
    + g.styled_contours.reduce((n, c) => n + c.points.length, 0)
    + g.connected_paths.reduce((n, p) => n + p.points.length, 0)
    + g.points.length + g.polygons.reduce((n, p) => n + p.vertices.length, 0)
    + g.inequality_mesh.length * 3 + g.polygon_mesh.length * 3
    + (g.periodic_lines?.length ?? 0) * 1000 + (g.data_plot ? 1000 : 0);
}

function warmStartRows(rows: SceneRow[], previous: SceneResult | null, documentKey: string) {
  if (!previous || previous.documentKey !== documentKey || previous.mode !== "2d") return new Map(rows.map(r => [r.id, r]));
  return new Map(rows.map(row => {
    const graph = row.graph, old = previous.rows.get(row.id)?.graph;
    // When zooming way out, the first low-res implicit pass can be nearly empty
    // and then the UI appears to delete the graph before tiled refinement fills
    // it back in. If the document did not change, keep the richer old geometry
    // as a visual warm start; refinement will replace its tiles with current
    // viewport samples as they arrive.
    if (graph?.quality === "partial" && old && !old.implicit_shader && !graph.implicit_shader && geometryWeight(old) > geometryWeight(graph) * 4) {
      return [row.id, { ...row, graph: { ...graph, ...old, quality: "partial" as const } } satisfies SceneRow];
    }
    return [row.id, row];
  }));
}

/** Last converged parameters per regression row, valid only while that row's source is unchanged. */
const warm = new Map<string, { source: string; parameters: { name: string; value: number }[] }>();

function withWarmStarts<T extends { regressions?: Record<string, EngineRegression> }>(document: T, expressions: EngineExpression[]) {
  if (!document.regressions) return document;
  const regressions = Object.fromEntries(Object.entries(document.regressions).map(([id, options]) => {
    const last = warm.get(id);
    const source = expressions.find(e => e.id === id)?.source;
    return [id, last && last.source === source ? { ...options, warm_start: last.parameters } : options];
  }));
  return { ...document, regressions };
}

function rememberFits(rows: SceneRow[], expressions: EngineExpression[]) {
  const live = new Set(rows.flatMap(r => r.regression ? [r.id] : []));
  for (const id of [...warm.keys()]) if (!live.has(id)) warm.delete(id);
  for (const row of rows) {
    const fit = row.regression;
    const source = expressions.find(e => e.id === row.id)?.source;
    if (!fit || !source) continue;
    const parameters = fit.parameters.flatMap(p => p.value !== null && Number.isFinite(p.value) ? [{ name: p.name, value: p.value }] : []);
    if (fit.converged && parameters.length === fit.parameters.length) warm.set(row.id, { source, parameters });
    else warm.delete(row.id);
  }
}

/** Pins each regression's residual name on its row once the engine has chosen one, so later edits never rename it. */
function pinResidualNames(rows: SceneRow[]) {
  const names = new Map(rows.flatMap(r => r.regression?.residual_variable ? [[r.id, r.regression.residual_variable] as const] : []));
  const unpinned = (r: Row) => r.kind === "expression" && names.has(r.id) && !r.regression?.residualVariable;
  if (!useGraph.getState().rows.some(unpinned)) return;
  useGraph.setState(s => ({ rows: s.rows.map(r => unpinned(r) && r.kind === "expression"
    ? { ...r, regression: { ...r.regression, residualVariable: names.get(r.id) } } : r) }));
}

async function run() {
  if (running) { dirty = true; return; }
  running = true;
  try { do {
    dirty = false;
    const { rows, settings, view, mode, camera, graphSize } = useGraph.getState();
    const doc = buildDocument(rows, { threeD: mode === "3d", decimalComma: settings.decimalComma });
    const paper = usesGraphSize(doc.expressions) ? graphSizeVariables(graphSize) : undefined;
    const h = cubeHalf(camera.zoom);
    const settledPass = mode !== "3d" || cameraSettled;
    const sh = mode === "3d" ? sampleHalf(h, cameraSettled) : h;
    const bounds = mode === "3d" ? { x_min: -sh, x_max: sh, y_min: -sh, y_max: sh } : padded(view);
    const id = seq;
    const controller = active = new AbortController();
    const document = { expressions: doc.expressions, angle_mode: settings.angleMode, complex_mode: settings.complex,
      hidden_graphs: [...doc.styles].filter(([, style]) => style.hidden).map(([id]) => id),
      ...(Object.keys(doc.regressions).length ? { regressions: doc.regressions } : {}),
      ...(Object.keys(doc.colors).length ? { colors: doc.colors } : {}),
      ...(Object.keys(doc.labels).length ? { labels: doc.labels } : {}),
      ...(paper ? { variables: paper } : {}),
      // In 3D, rho=… and r=… are spherical and cylindrical surfaces, as in Desmos 3D.
      ...(mode === "3d" ? { three_d: true } : {}) };
    // The previous answer only seeds the solver, so it stays out of the key: a refit must not look like a new document.
    const documentKey = JSON.stringify(document);
    const request = withWarmStarts(document, doc.expressions);
    latestDocument = { key: documentKey, document: request };
    tileStore.noteDocument(doc.expressions.map(e => e.id));
    const full = sampling();
    const preview = parameterMotion && performance.now() - parameterChangedAt < parameterStillMs;
    // A preview does PREVIEW_DENSITY of the work in every family: samples along a
    // curve scale linearly, a parametric surface's n×n grid by the square root and
    // an implicit surface's n³ grid by the cube root.
    // A live 3D zoom additionally lowers density (lodScale), compensating for the tier cube being larger than the visible one.
    const lod = lodScale(settledPass, sh, h);
    const density = { ...full, samples: preview ? Math.round(full.samples * PREVIEW_DENSITY) : Math.round(full.samples * lod.samples),
      implicit_surface_resolution: preview ? Math.max(8, Math.round(full.implicit_surface_resolution * Math.cbrt(PREVIEW_DENSITY)))
        : settledPass ? full.implicit_surface_resolution : Math.max(8, Math.round(full.implicit_surface_resolution * lod.volume)),
      // The shader flag follows availability; graphs whose own style needs CPU geometry opt out individually.
      prefer_implicit_shader: shadersAvailable, cpu_implicit_ids: cpuOnlyGraphIds(doc.styles), hidden_line_ids: hiddenLineGraphIds(doc.styles),
      // Log axes: the view and the geometry are in log₁₀ along them (graph/axes.ts).
      log_x: mode === "2d" && !!settings.xLog, log_y: mode === "2d" && !!settings.yLog };
    if (preview) {
      clearTimeout(finalPass);
      const settle = () => {
        const remaining = parameterChangedAt + parameterStillMs - performance.now();
        if (remaining > 0) { finalPass = setTimeout(settle, remaining); return; }
        finalPass = undefined;
        // Let a sample in flight land first, as parameter motion does: a ticker whose
        // steps are further apart than the still window would otherwise cancel every
        // sample before it finished, and the graph would never change.
        if (running) dirty = true;
        else requestScene();
      };
      finalPass = setTimeout(settle, parameterStillMs);
    }
    const key = documentKey + "\n" + JSON.stringify([bounds, mode, density.samples, density.prefer_implicit_shader, density.cpu_implicit_ids, density.hidden_line_ids, density.log_x, density.log_y,
      [density.implicit_surface_resolution, Math.round(lod.grid * 1000)],
      typeof window === "undefined" ? [1600, 1000, 1] : [window.innerWidth, window.innerHeight, window.devicePixelRatio || 1]]);
    // One interim frame from world-aligned tiles: only missing tiles are sampled, then the whole is composed.
    // False means "not handled" (too many tiles), and the exact path below runs instead.
    const tilePass = async (): Promise<boolean> => {
      const span = view.xMax - view.xMin;
      const level = tileLevel = levelFor(span, tileLevel);
      const cover = coverTiles(bounds, level);
      if (!cover) return false;
      const tileDensity = { ...density, samples: tileSamples(full.samples), contour_resolution: CONTOUR_TILE_MAX };
      const stamp = documentKey + "\n" + JSON.stringify([tileDensity, typeof window === "undefined" ? [1600, 1000, 1] : [window.innerWidth, window.innerHeight, window.devicePixelRatio || 1]]) + "\n";
      const ordered = orderTiles(cover, { x: (view.xMin + view.xMax) / 2, y: (view.yMin + view.yMax) / 2 }, panDirection, span);
      const missing = ordered.filter(t => !tileRows.get(stamp + tileKey(t)));
      if (missing.length) useScene.setState({ busy: true });
      try {
        await Promise.all(missing.map(async t => {
          const b = tileBounds(t);
          const out = await engine<{ rows: SceneRow[] }>({ operation: "scene", latex: true, viewport: b, options: tileDensity, document: request }, controller.signal);
          if (controller.signal.aborted) return;
          paintScene(out.rows);
          tileRows.set(stamp + tileKey(t), clipRows(out.rows, b));
        }));
      } catch (error) {
        if (id === seq && !controller.signal.aborted) useScene.setState({ busy: false, failure: error instanceof Error ? error.message : String(error) });
        return true;
      }
      if (id !== seq || controller.signal.aborted) return true;
      const parts = cover.map(t => tileRows.get(stamp + tileKey(t)));
      if (parts.some(p => !p)) return false;
      const rows = composeRows(parts as SceneRow[][], (tileBounds(cover[0]).x_max - tileBounds(cover[0]).x_min) / tileDensity.samples / 4);
      useScene.setState({ result: withConditions({ rows, doc, bounds: unionBounds(cover), mode, seq: id, documentKey, interim: true }), busy: false, failure: null });
      return true;
    };
    const shown = useScene.getState().result;
    const tilesPass = panTilesEnabled() && panning && mode === "2d" && !preview && shown?.mode === "2d" && shown.documentKey === documentKey;
    const cached = tilesPass ? undefined : cache.get(key);
    if (tilesPass && await tilePass()) {
      // interim frame published; the settle timer schedules the exact pass
    } else if (cached) {
      useScene.setState({ result: withConditions({ ...cached, doc, seq: id, documentKey }), busy: false, failure: null });
    } else {
      useScene.setState({ busy: true, since: performance.now(), stopped: false });
      try {
        const started = performance.now();
        const out = await engine<{ rows: SceneRow[] }>({
          operation: "scene", latex: true, viewport: bounds,
          options: { ...density, contour_resolution: mode === "2d" ? firstContour : preview ? Math.round(64 * Math.sqrt(PREVIEW_DENSITY)) : Math.max(16, Math.round(64 * lod.grid)) }, document: request,
        }, controller.signal);
        if (preview && mode === "2d") {
          // Lattice work grows with the square of its resolution.
          const elapsed = Math.max(1, performance.now() - started), budget = parameterStillMs / 3;
          const fit = firstContour * Math.sqrt(budget / elapsed);
          firstContour = Math.round(Math.min(CONTOUR_TILE_MAX, Math.max(CONTOUR_FIRST, Math.sqrt(firstContour * fit))));
        }
        paintScene(out.rows);
        rememberFits(out.rows, doc.expressions);
        if (id === seq) {
          pinResidualNames(out.rows);
          const previous = useScene.getState().result;
          const initial: SceneResult = withConditions({ rows: warmStartRows(out.rows, previous, documentKey), doc, bounds, mode, seq: id, documentKey, ...(settledPass ? {} : { live: true }) });
          useScene.setState({ result: initial, failure: null });
          // A preview is replaced by the full pass; refining it would be wasted work.
          if (preview) useScene.setState({ busy: true });
          else if (mode === "2d" && out.rows.some(row => row.graph && needsRefinement(row.graph))) {
            // A new camera gets a preview immediately; it never awaits this
            // generation's background refinement, including native invocations.
            void (async () => {
              const cancelled = () => id !== seq || controller.signal.aborted;
              // Tile batches can land several times per frame; each publication
              // rebuilds and uploads the picture, so show at most one per frame.
              const published = latestPerFrame<Map<string, SceneRow>>(refined => {
                if (!cancelled()) useScene.setState({ result: withConditions({ rows: refined, doc, bounds, mode, seq: id, documentKey }) });
              });
              const prepared = await prepare(documentKey, request);
              // Everything besides tile bounds/resolution that shapes a tile's samples.
              const tileKey = JSON.stringify([mode, density]);
              if (cancelled()) return;
              if (!prepared.fallback) await refineScene({
                prepared, rows: initial.rows, bounds,
                visible: { x_min: view.xMin, x_max: view.xMax, y_min: view.yMin, y_max: view.yMax },
                width: typeof window === "undefined" ? 1600 : window.innerWidth * Math.min(2, window.devicePixelRatio || 1),
                height: typeof window === "undefined" ? 1000 : window.innerHeight * Math.min(2, window.devicePixelRatio || 1),
                cancelled, cacheKey: tileKey, store: tileStore,
                sample: async (prepared, viewport, resolution, ids) => paintScene((await engine<{ rows: SceneRow[] }>({ operation: "sample_scene", prepared, ids, viewport,
                  options: { ...density, samples: 600, contour_resolution: resolution } }, controller.signal)).rows, true),
                publish: refined => { if (!cancelled()) published.offer(refined); },
              });
              published.flush();
              if (!cancelled()) {
                const result = useScene.getState().result!;
                cache.set(key, result);
                useScene.setState({ busy: false });
              }
            })().catch(error => {
              if (id === seq && !controller.signal.aborted) useScene.setState({ busy: false,
                failure: error instanceof Error ? error.message : String(error) });
            });
          } else {
            cache.set(key, initial);
            useScene.setState({ busy: false });
          }
        }
      } catch (error) {
        if (id === seq && !controller.signal.aborted) useScene.setState({ busy: false,
          failure: error instanceof Error ? error.message : String(error) });
      }
    }
    // Check again after awaited work so edits and camera moves always win.
    const latest = useGraph.getState();
    if (latest.rows !== rows || latest.settings.angleMode !== settings.angleMode || latest.settings.complex !== settings.complex
      || !latest.settings.xLog !== !settings.xLog || !latest.settings.yLog !== !settings.yLog
      || latest.mode !== mode || (mode === "2d" ? latest.view !== view && needsSampling(latest.view, bounds)
        : cubeNeedsSample({ half: sh, live: !settledPass }, cubeHalf(latest.camera.zoom), cameraSettled))) dirty = true;
    // Browser cancellation can settle before the queued animation frame. Let
    // that frame start the next generation, rather than calculating it twice.
    if (dirty && (frame || settleTimer)) break;
    if (dirty) {
      // Animation may have advanced while this sample was running. Retire its
      // background refinement before sampling the latest values in the loop.
      ++seq;
      controller.abort();
    }
  } while (dirty); retriedAfterThrow = false; } catch (error) {
    // A throw outside the inner handlers (or from a subscriber) must not leave running stuck, or the graph never updates again.
    try { useScene.setState({ busy: false, failure: error instanceof Error ? error.message : String(error) }); } catch { /* subscriber failed too */ }
    // A change that arrived mid-run was only flagged (a slider drag schedules no frame), so retry once;
    // the one-shot flag stops a deterministic throw from re-running every frame.
    if (dirty && !retriedAfterThrow) { retriedAfterThrow = true; queueMicrotask(() => requestScene()); }
  } finally { running = false; }
}

function endPan() { clearTimeout(panSettleTimer); panSettleTimer = undefined; panning = false; }
const within = (inner: Bounds, outer: Bounds) =>
  inner.x_min >= outer.x_min && inner.x_max <= outer.x_max && inner.y_min >= outer.y_min && inner.y_max <= outer.y_max;

let frame = 0;
let settleTimer: ReturnType<typeof setTimeout> | undefined;
let maximumTimer: ReturnType<typeof setTimeout> | undefined;
function clearSamplingTimers() {
  clearTimeout(settleTimer); clearTimeout(maximumTimer);
  settleTimer = maximumTimer = undefined;
}
/** An animation export wants every frame at full density, not the preview a moving slider gets. */
let exactFrames = false;
export const setExactFrames = (on: boolean) => { exactFrames = on; };
/** True when no sample is running or queued: what the scene shows is final (refinement aside, which `busy` covers). */
export const sceneIdle = () => !running && !dirty && !frame && !settleTimer && !finalPass && !useScene.getState().busy;

/** Transform every frame, sample periodically THROUGHOUT a gesture, then once
 * at rest. Do not kill an in-flight worker on every wheel tick, or wait for an
 * arbitrarily long gesture to end before extending the visible curve. */
function requestScene(delay = 0, maximumDelay = 120) {
  const schedule = () => {
    clearSamplingTimers();
    ++seq;
    active?.abort();
    // Moving or editing after a Stop asks to draw again, cached or not.
    if (useScene.getState().stopped) useScene.setState({ stopped: false });
    if (running) dirty = true;
    if (frame) return;
    frame = requestAnimationFrame(() => { frame = 0; void run(); });
  };
  if (delay) {
    useScene.setState({ busy: true });
    clearTimeout(settleTimer);
    settleTimer = setTimeout(schedule, delay);
    if (maximumDelay > 0) maximumTimer ??= setTimeout(schedule, maximumDelay);
  } else schedule();
}

/** `width` and `height` are the graph paper's size in pixels, as in Desmos. */
const GRAPH_SIZE_WORD = /\\operatorname\{(?:width|height)\}|(?<![A-Za-z\\])(?:width|height)(?![A-Za-z])/;
function usesGraphSize(expressions: { source: string }[]): boolean {
  return expressions.some(e => GRAPH_SIZE_WORD.test(e.source));
}
export function graphSizeVariables(size: { width: number; height: number }) {
  return { width: { type: "number", value: size.width }, height: { type: "number", value: size.height } };
}

/** Redirect progressive work whenever the document or visible window changes. */
export function startSceneSync() {
  let last = useGraph.getState();
  requestScene();
  const unsubscribe = useGraph.subscribe((s) => {
    const docChanged = s.rows !== last.rows || s.settings.angleMode !== last.settings.angleMode || s.settings.complex !== last.settings.complex || s.mode !== last.mode
      || !s.settings.decimalComma !== !last.settings.decimalComma || !s.settings.xLog !== !last.settings.xLog || !s.settings.yLog !== !last.settings.yLog
      || (s.graphSize !== last.graphSize && usesGraphSize(buildDocument(s.rows).expressions));
    const parameterChanged = s.rows !== last.rows && s.settings === last.settings && s.mode === last.mode
      && numericValuesChanged(last.rows, s.rows);
    const viewChanged = s.view !== last.view && s.mode === "2d";
    const panStep = { x: (s.view.xMin + s.view.xMax - last.view.xMin - last.view.xMax) / 2, y: (s.view.yMin + s.view.yMax - last.view.yMin - last.view.yMax) / 2 };
    const cameraChanged = s.camera.zoom !== last.camera.zoom && s.mode === "3d";
    const zoomChanged = viewChanged && (s.view.xMax - s.view.xMin !== last.view.xMax - last.view.xMin
      || s.view.yMax - s.view.yMin !== last.view.yMax - last.view.yMin);
    last = s;
    if (docChanged) {
      // A costly sum can take longer than one animation frame. Finish and show
      // the in-flight sample, then skip straight to the newest slider values;
      // cancelling every frame would prevent any animation result appearing.
      // Only parameter motion is previewed; any other edit gets full quality at once.
      parameterMotion = parameterChanged && !exactFrames;
      if (parameterChanged) {
        const now = performance.now();
        parameterStillMs = Math.min(PARAMETER_STILL_MAX_MS, Math.max(PARAMETER_STILL_MIN_MS, 3 * (now - parameterChangedAt)));
        parameterChangedAt = now;
      }
      else { clearTimeout(finalPass); finalPass = undefined; }
      if (parameterChanged && running) { dirty = true; return; }
      return requestScene();
    }
    // 3D zoom redraws the existing mesh in the new box at once. Resample all
    // through the gesture, but never by aborting: a sample in flight lands (so
    // zooming out fills the box progressively instead of leaving the old mesh
    // shrinking in an empty cube until the gesture ends), and the loop then
    // samples the newest zoom. Aborting on every wheel tick would mean nothing
    // finishes while the wheel moves.
    if (cameraChanged) {
      cameraSettled = false;
      clearTimeout(zoomSettleTimer);
      zoomSettleTimer = setTimeout(() => {
        zoomSettleTimer = undefined;
        cameraSettled = true;
        if (running) dirty = true; else requestScene();
      }, sceneTiming.zoomSettleMs);
      const shown = useScene.getState().result;
      if (shown?.mode === "3d" && !cubeNeedsSample({ half: resultHalf(shown.bounds), live: !!shown.live }, cubeHalf(s.camera.zoom), false)) return;
      return running ? undefined : requestScene();
    }
    if (zoomChanged) { endPan(); return requestScene(90); }
    if (viewChanged && panTilesEnabled()) {
      panning = true;
      if (panStep.x || panStep.y) panDirection = panStep;
      clearTimeout(panSettleTimer);
      panSettleTimer = setTimeout(() => {
        panSettleTimer = undefined; panning = false;
        // The exact pass on the padded view; skipped when the picture on screen is already exact.
        if (useScene.getState().result?.interim) { if (running) dirty = true; else requestScene(); }
      }, PAN_SETTLE_MS);
    }
    if (viewChanged) {
      // A sample in flight covers a 25% margin around the view it started from;
      // cancelling it on every pointer move means none finishes during a long pan.
      // Let it land; the loop resamples the newest view if it no longer covers it.
      if (running) return;
      const result = useScene.getState().result;
      // Unfinished work is prioritized for the old visible window. Redirect it
      // on a pan so the newly exposed margin cannot stay coarse indefinitely.
      const partial = result && !result.interim && [...result.rows.values()].some(row => row.graph?.quality === "partial");
      // An interim result covers whole tiles around the padded view: it is enough while the padded view stays inside.
      const uncovered = result?.interim ? !within(padded(s.view), result.bounds) : needsSampling(s.view, result?.bounds);
      if (running || useScene.getState().busy || partial || uncovered) requestScene();
    }
  });
  return () => { endPan(); tileLevel = undefined; unsubscribe(); ++seq; active?.abort(); clearSamplingTimers(); clearTimeout(finalPass); finalPass = undefined; parameterMotion = false;
    clearTimeout(zoomSettleTimer); zoomSettleTimer = undefined; cameraSettled = true; };
}
