import { axisArrows, polarGuides, pointLabelLayout, quadrantClip, type ExportPointLabel } from "./guides";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { nearestImportantPoint, POINT_LABELS, type GraphPoint } from "../lib/graph-points";
import { formatKeyCoordinate, formatPointLabel } from "../lib/format";
import type { Pt } from "../lib/types";
import { disableExpressionShaders, refineKeyPoints, sampleKeyPointGeometry, useScene, type KeyPointQuery } from "../engine/scene";
import { resolveKeyPoints } from "../engine/key-points";
import { sliderDisplay } from "../state/sliders";
import { useGraph } from "../state/store";
import { containAspect, DEFAULT_VIEW, DEFAULT_SLIDER, PROJECTOR_SCALE, type ExpressionRow, type TableRow, type View2D } from "../state/model";
import { onThemeChange, rgb, themeVar } from "./colors";
import { Renderer2D } from "./renderers/2d";
import type { Transform } from "./layer-types";
import { build2D, type Built2D } from "./layers";
import { axisTicks, defaultView, logAxes, realPoint, realValue, squareUnits, viewValue, type LogAxes } from "./log-axes";
import { isNumber, pointParts, roundTo, sliderParts } from "./points";
import { CurveIndex } from "./curve-index";
import { registerPlot } from "./exporter";
import { watchPixelRatio } from "./dpr";
import { runClick } from "../engine/actions";
import { imagePlacements, type ImagePlacement } from "./images";
import { GridTracker, nearRoundingTie, textWidth } from "./gridCache";
import { useShallow } from "zustand/react/shallow";
import { registerCommand, withKeys } from "../lib/shortcuts";

type Label = { x: number; y: number; text: string; kind?: string; color?: string; feature?: GraphPoint };

const fmt = (n: number, d: number) => {
  const s = Number(n.toFixed(d)).toString();
  return s.replace("-", "−");
};

/** Keep units square: stretch y to the canvas aspect around the current centre. */
export function fitAspect(v: View2D, width: number, height: number): View2D {
  if (!width || !height) return v;
  const cy = v.yMin + (v.yMax - v.yMin) / 2, half = (v.xMax - v.xMin) / 2 * (height / width);
  return { ...v, yMin: cy - half, yMax: cy + half };
}

/**
 * `refineKeyPoints` with queries and answers in view coordinates. The engine refines in real
 * values, so on a log axis a coordinate is 10ᵘ going in and log₁₀ coming out, and a search
 * window of w decades around u is about u·ln 10·w in value.
 */
function refineInView(documentKey: string, queries: KeyPointQuery[], log: LogAxes, signal?: AbortSignal) {
  if (!log.x && !log.y) return refineKeyPoints(documentKey, queries, signal);
  const real = queries.map((q) => {
    const x = realValue(log.x, q.x), y = q.y === undefined ? undefined : realValue(log.y, q.y);
    return { ...q, x, y, window: log.x ? x * Math.LN10 * q.window : q.window,
      window_y: log.y && y !== undefined && q.window_y !== undefined ? y * Math.LN10 * q.window_y : q.window_y };
  });
  return refineKeyPoints(documentKey, real, signal).then((points) => points?.map((p) => {
    if (!p) return null;
    const x = viewValue(log.x, p.x), y = viewValue(log.y, p.y);
    return Number.isFinite(x) && Number.isFinite(y) ? { x, y } : null;
  }) ?? null);
}

export function Plot2D() {
  const host = useRef<HTMLDivElement>(null);
  const gridCanvas = useRef<HTMLCanvasElement>(null);
  const glCanvas = useRef<HTMLCanvasElement>(null);
  const topCanvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<Renderer2D | null>(null);
  const size = useRef({ width: 0, height: 0 });
  const built = useRef<Built2D | null>(null);
  const curveIndex = useRef<CurveIndex | null>(null);
  const revision = useRef(0);
  const lastPaint = useRef<unknown[]>([]);
  /** Bumped after each geometry upload, for anything derived from `built`. */
  const [builtSeq, setBuiltSeq] = useState(0);
  const [glError, setGlError] = useState<string | null>(null);
  const [trace, setTrace] = useState<Label | null>(null);
  const [pinned, setPinned] = useState<Label | null>(null);
  /** The point under the pointer, for labels shown only on hover. */
  const [hovered, setHovered] = useState<{ id: string; index: number } | null>(null);
  const [keyPoints, setKeyPoints] = useState<GraphPoint[]>([]);
  const keyRef = useRef<GraphPoint[]>([]);
  keyRef.current = keyPoints;
  const traceRef = useRef<Label | null>(null);
  const exportLabels = useRef<ExportPointLabel[]>([]);
  const traceRequest = useRef<AbortController | null>(null);
  const clickRequest = useRef<AbortController | null>(null);
  traceRef.current = trace;

  const settings = useGraph((s) => s.settings);
  const selection = useGraph((s) => s.selection);
  // Only rows that shape the overlay: point labels and images (folders hide images). Other rows
  // (every slider tick rewrites one) keep their identity, so this stays shallow-equal and the
  // component does not re-render.
  const plotRows = useGraph(useShallow((s) => s.rows.filter((r) => r.kind === "image" || r.kind === "folder" || (r.kind === "expression" && !!r.label?.trim()))));
  const result = useScene((s) => s.result);

  const transform = (v: View2D = useGraph.getState().view): Transform => {
    const { width, height } = size.current;
    return { cx: v.xMin + (v.xMax - v.xMin) / 2, cy: v.yMin + (v.yMax - v.yMin) / 2, sx: width / (v.xMax - v.xMin), sy: height / (v.yMax - v.yMin), width, height, dpr: Math.min(2, devicePixelRatio || 1) };
  };
  const toScreen = (p: Pt, t = transform()) => ({ x: t.width / 2 + (p.x - t.cx) * t.sx, y: t.height / 2 - (p.y - t.cy) * t.sy });
  const toWorld = (x: number, y: number, t = transform()) => ({ x: t.cx + (x - t.width / 2) / t.sx, y: t.cy - (y - t.height / 2) / t.sy });

  // ---- drawing ------------------------------------------------------------
  const frame = useRef(0);
  const schedule = () => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => { frame.current = 0; paint(); });
  };

  /** Returns true when the canvas shows a final frame (nothing compiling or refining). */
  const paint = (force = false): boolean => {
    const t = transform();
    if (!t.width || !t.height) return true;
    const signature = [t.cx, t.cy, t.sx, t.sy, t.width, t.height, t.dpr, useGraph.getState().settings, revision.current];
    if (force || signature.some((value, i) => value !== lastPaint.current[i])) {
      // GPU still busy with the last frame: draw the newest view when it is free,
      // so grid, curves and labels move together and lag cannot accumulate.
      if (!force && renderer.current && !renderer.current.ready()) { schedule(); return false; }
      drawGrid(t, force);
      // A frame with placeholders is not final: the next paint must draw it again.
      const complete = renderer.current?.draw(t, useScene.getState().busy) ?? true;
      lastPaint.current = complete ? signature : [];
      drawTop(t);
      return complete;
    }
    drawTop(t);
    return true;
  };

  /** What the grid canvas currently shows, so a pure pan can reuse it (see gridCache.ts). */
  const gridState = useRef(new GridTracker());
  const themeEpoch = useRef(0);
  const settleTimer = useRef(0);

  const drawGrid = (t: Transform, force = false) => {
    const c = gridCanvas.current!, ctx = c.getContext("2d")!;
    const { width, height, dpr } = t;
    if (c.width !== Math.round(width * dpr)) { c.width = Math.round(width * dpr); }
    if (c.height !== Math.round(height * dpr)) { c.height = Math.round(height * dpr); }
    const s = useGraph.getState().settings;
    const log = logAxes(s);
    const world = { x0: toWorld(0, 0, t).x, x1: toWorld(width, 0, t).x, y0: toWorld(0, height, t).y, y1: toWorld(0, 0, t).y };
    const sx = axisTicks(log.x, world.x0, world.x1, t.sx, s.gridSpacing, s.xTickStep), sy = axisTicks(log.y, world.y0, world.y1, t.sy, s.gridSpacing, s.yTickStep);
    const scale = s.projector ? PROJECTOR_SCALE : 1;
    // A log axis has no zero: the other axis is pinned to the edge, as when the origin is off screen.
    const zero = toScreen({ x: 0, y: 0 }, t), o = { x: log.x ? -1 : zero.x, y: log.y ? height + 1 : zero.y };
    // Pan reuse: only when everything but the centre is unchanged and the origin is on screen
    // (axes pinned to an edge do not move with the content).
    const rigid = o.x >= 0 && o.x <= width && o.y >= 0 && o.y <= height && !s.firstQuadrant && !s.polarGrid;
    const key = [t.sx, t.sy, width, height, dpr, s, themeEpoch.current];
    const { plan, timer } = gridState.current.decide({
      force, next: t, sx: t.sx, sy: t.sy, width, height, dpr, key, rigid,
      hasTie: () => {
        const tie = (v: number) => nearRoundingTie(v);
        for (const x of [...sx.minor, ...sx.major]) if (tie(toScreen({ x, y: 0 }, t).x)) return true;
        for (const y of [...sy.minor, ...sy.major]) if (tie(toScreen({ x: 0, y }, t).y)) return true;
        return tie(o.x) || tie(o.y);
      },
      margin: () => {
        // Label overhang past the culling zone, axis captions, and the flip zones near the edges.
        ctx.font = `${13 * scale}px 'Latin Modern'`;
        let ext = 0;
        const tick = (label: string | null) => { if (label) ext = Math.max(ext, textWidth(ctx, label) / 2); };
        for (const x of sx.major) tick(sx.label(x));
        for (const y of sy.major) tick(sy.label(y));
        ctx.font = `italic ${16 * scale}px 'Latin Modern'`;
        for (const label of [s.xLabel, s.yLabel]) if (label) ext = Math.max(ext, textWidth(ctx, label));
        return 48 * scale + ext;
      },
    });
    if (timer === "clear" || timer === "arm") window.clearTimeout(settleTimer.current);
    if (plan.kind === "skip") return;
    ctx.save();
    if (plan.kind === "shift") {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.globalCompositeOperation = "copy";
      ctx.drawImage(c, plan.dx * dpr, plan.dy * dpr);
      ctx.globalCompositeOperation = "source-over";
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.beginPath();
      for (const r of plan.redraw) ctx.rect(r.x, r.y, r.w, r.h);
      ctx.clip();
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const v = themeVar;
    ctx.fillStyle = v("--graph");
    ctx.fillRect(0, 0, width, height);
    const vline = (x: number) => { const X = Math.round(toScreen({ x, y: 0 }, t).x) + 0.5; ctx.moveTo(X, 0); ctx.lineTo(X, height); };
    const hline = (y: number) => { const Y = Math.round(toScreen({ x: 0, y }, t).y) + 0.5; ctx.moveTo(0, Y); ctx.lineTo(width, Y); };
    // First quadrant only: grid and axes stop at the origin.
    ctx.save();
    if (s.firstQuadrant && !log.x && !log.y) {
      const clip = quadrantClip(t, o);
      ctx.beginPath(); ctx.rect(clip.x, 0, clip.width, clip.height); ctx.clip();
    }
    if (s.grid && s.polarGrid && sx.step && sy.step) drawPolarGrid(ctx, t, o, Math.min(sx.step.major, sy.step.major), Math.min(sx.step.minor, sy.step.minor), s.minorGrid, v("--grid"), v("--grid-2"), scale);
    else if (s.grid) {
      if (s.minorGrid) {
        ctx.beginPath();
        ctx.strokeStyle = v("--grid-2");
        ctx.lineWidth = scale;
        sx.minor.forEach(vline);
        sy.minor.forEach(hline);
        ctx.stroke();
      }
      ctx.beginPath();
      ctx.strokeStyle = v("--grid");
      ctx.lineWidth = scale;
      sx.major.forEach(vline);
      sy.major.forEach(hline);
      ctx.stroke();
    }
    // Axes, pinned to the edge when the origin is off screen so numbers stay readable.
    const ax = Math.round(Math.min(Math.max(o.y, 0), height)) + 0.5, ay = Math.round(Math.min(Math.max(o.x, 0), width)) + 0.5;
    ctx.beginPath();
    ctx.strokeStyle = v("--axis");
    ctx.lineWidth = 1.8 * scale;
    if (s.xAxis && o.y >= 0 && o.y <= height) { ctx.moveTo(0, ax); ctx.lineTo(width, ax); }
    if (s.yAxis && o.x >= 0 && o.x <= width) { ctx.moveTo(ay, 0); ctx.lineTo(ay, height); }
    ctx.stroke();
    ctx.restore();
    if (s.arrows) {
      ctx.fillStyle = v("--axis");
      const arrow = (x: number, y: number, dx: number, dy: number) => {
        ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(x - dx * 9 - dy * 4, y - dy * 9 + dx * 4); ctx.lineTo(x - dx * 9 + dy * 4, y - dy * 9 - dx * 4); ctx.fill();
      };
      const showX = s.xAxis && o.y >= 0 && o.y <= height;
      const showY = s.yAxis && o.x >= 0 && o.x <= width;
      for (const tip of axisArrows(s, width, height, ax, ay, showX, showY)) arrow(...tip);
    }
    if (s.axisNumbers && (s.xAxisNumbers || s.yAxisNumbers) && (s.xAxis || s.yAxis)) {
      ctx.font = `${13 * scale}px 'Latin Modern'`;
      ctx.fillStyle = v("--muted");
      ctx.strokeStyle = v("--graph");
      ctx.lineWidth = 4;
      ctx.lineJoin = "round";
      const text = (str: string, x: number, y: number) => { ctx.strokeText(str, x, y); ctx.fillText(str, x, y); };
      const below = ax + 16 * scale > height - 4;
      ctx.textAlign = "center";
      ctx.textBaseline = below ? "bottom" : "top";
      const hidden = (value: number, axis: boolean, log: boolean) => !axis || (s.firstQuadrant && !log && value < 0);
      for (const x of sx.major) {
        const label = sx.label(x);
        if (!s.axisNumbers || !s.xAxisNumbers || label === null || hidden(x, s.xAxis, log.x)) continue;
        const X = toScreen({ x, y: 0 }, t).x;
        if (X < 12 || X > width - 12) continue;
        text(label, X, below ? ax - 4 : ax + 4);
      }
      const left = ay - 8 < 30;
      ctx.textAlign = left ? "left" : "right";
      ctx.textBaseline = "middle";
      for (const y of sy.major) {
        const label = sy.label(y);
        if (!s.axisNumbers || !s.yAxisNumbers || label === null || hidden(y, s.yAxis, log.y)) continue;
        const Y = toScreen({ x: 0, y }, t).y;
        if (Y < 10 || Y > height - 10) continue;
        text(label, left ? ay + 6 : ay - 6, Y);
      }
      if (s.xAxisNumbers && s.yAxisNumbers && s.xAxis && s.yAxis && o.x >= 0 && o.x <= width && o.y >= 0 && o.y <= height) { ctx.textAlign = "right"; ctx.textBaseline = "top"; text("0", ay - 5, ax + 4); }
    }
    if (s.xLabel || s.yLabel) {
      ctx.font = `italic ${16 * scale}px 'Latin Modern'`;
      ctx.fillStyle = v("--text");
      ctx.strokeStyle = v("--graph");
      ctx.lineWidth = 4;
      ctx.lineJoin = "round";
      if (s.xAxis && s.xLabel) { ctx.textAlign = "right"; ctx.textBaseline = "bottom"; ctx.strokeText(s.xLabel, width - 12, ax - 6); ctx.fillText(s.xLabel, width - 12, ax - 6); }
      if (s.yAxis && s.yLabel) { ctx.textAlign = "left"; ctx.textBaseline = "top"; ctx.strokeText(s.yLabel, ay + 8, 10); ctx.fillText(s.yLabel, ay + 8, 10); }
    }
    ctx.restore();
    gridState.current.commit(key, t.cx, t.cy, rigid);
    // The shifted bitmap equals a fresh draw up to float noise in label phase; once the view
    // rests, repaint the grid in full so the final picture is exactly a fresh draw.
    if (timer === "arm") settleTimer.current = window.setTimeout(() => { const n = transform(); if (n.width && n.height) drawGrid(n, true); }, 150);
  };

  /** Key points (grey open dots) and the trace dot draw above the curves. */
  const topDrawn = useRef(false);
  const drawTop = (t: Transform) => {
    const c = topCanvas.current!;
    const tr = traceRef.current, empty = !keyRef.current.length && !tr;
    // Nothing to draw and nothing left over from the last frame; a resize clears the canvas anyway.
    if (empty && !topDrawn.current) return;
    topDrawn.current = !empty;
    const ctx = c.getContext("2d")!;
    const { width, height, dpr } = t;
    if (c.width !== Math.round(width * dpr) || c.height !== Math.round(height * dpr)) { c.width = Math.round(width * dpr); c.height = Math.round(height * dpr); }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    const css = { getPropertyValue: themeVar };
    for (const p of keyRef.current) {
      const s = toScreen(p, t);
      ctx.beginPath();
      ctx.arc(s.x, s.y, 4.5, 0, Math.PI * 2);
      ctx.fillStyle = css.getPropertyValue("--graph");
      ctx.fill();
      ctx.lineWidth = 2;
      ctx.strokeStyle = css.getPropertyValue("--muted");
      ctx.stroke();
    }
    if (tr) {
      const s = toScreen(tr, t);
      ctx.beginPath();
      ctx.arc(s.x, s.y, 5, 0, Math.PI * 2);
      ctx.fillStyle = tr.color ?? css.getPropertyValue("--text");
      ctx.fill();
    }
  };

  // ---- setup ------------------------------------------------------------
  useEffect(() => {
    const canvas = glCanvas.current!;
    const setup = () => {
      try {
        renderer.current = new Renderer2D(canvas, disableExpressionShaders, schedule);
        renderer.current.background = rgb("--graph");
        // Software WebGL can spend a long time drawing full-screen shaders.
        if (renderer.current.softwareRendering) disableExpressionShaders();
        setGlError(null);
      } catch (error) {
        setGlError(error instanceof Error ? error.message : String(error));
      }
    };
    const restored = () => { setup(); rebuild(); schedule(); };
    const lost = (event: Event) => {
      event.preventDefault();
      renderer.current?.dispose();
      renderer.current = null;
    };
    canvas.addEventListener("webglcontextlost", lost);
    canvas.addEventListener("webglcontextrestored", restored);
    setup();
    const ro = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      const prev = size.current;
      size.current = { width, height };
      const s = useGraph.getState();
      s.setGraphSize(width, height);
      if (squareUnits(s.settings) && width && height) {
        // Fit saved bounds in full. Only a fresh graph starts with a fixed horizontal span.
        const v = s.view;
        const next = prev.width
          ? (() => {
              const ppu = prev.width / (v.xMax - v.xMin), cx = v.xMin + (v.xMax - v.xMin) / 2, cy = v.yMin + (v.yMax - v.yMin) / 2;
              return { xMin: cx - width / ppu / 2, xMax: cx + width / ppu / 2, yMin: cy - height / ppu / 2, yMax: cy + height / ppu / 2 };
            })()
          : (v === DEFAULT_VIEW ? fitAspect : containAspect)(v, width, height);
        s.setLayoutView(next);
      }
      schedule();
    });
    ro.observe(host.current!);
    const stopDpr = watchPixelRatio(schedule);
    const off = onThemeChange(() => {
      themeEpoch.current++;
      if (renderer.current) renderer.current.background = rgb("--graph");
      rebuild();
    });
    const unregister = registerPlot({ canvases: () => [gridCanvas.current!, glCanvas.current!, topCanvas.current!], built: () => built.current, transform: () => transform(), paint: () => paint(true),
      images: () => { const s = useGraph.getState(); return imagePlacements(s.rows, useScene.getState().result?.rows, s.settings.angleMode === "degrees"); }, labels: () => exportLabels.current });
    return () => {
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", restored);
      traceRequest.current?.abort(); clickRequest.current?.abort(); ro.disconnect(); stopDpr(); off(); unregister(); cancelAnimationFrame(frame.current); clearTimeout(settleTimer.current); renderer.current?.dispose(); renderer.current = null; };
  }, []);

  const rebuild = () => {
    traceRequest.current?.abort();
    // A refined tile replaces the curve geometry, but exact feature labels are
    // already tied to the selected document and should survive its redraws.
    setTrace(previous => previous?.feature ? previous : null);
    const r = useScene.getState().result;
    if (!r || r.mode !== "2d" || !renderer.current) return;
    const b = build2D(r, useGraph.getState().rows, useGraph.getState().settings.projector ? PROJECTOR_SCALE : 1);
    built.current = b;
    curveIndex.current = new CurveIndex(b.pick.curves, r.bounds);
    revision.current++;
    setBuiltSeq((n) => n + 1);
    const t = transform();
    renderer.current.setLayers(b.layers, { x: (r.bounds.x_min + r.bounds.x_max) / 2, y: (r.bounds.y_min + r.bounds.y_max) / 2 }, t.sx || 1,
      { bounds: r.bounds, sy: t.sy || 1 });
    schedule();
  };
  useEffect(rebuild, [result, settings.projector]);
  // A pending scene may have been showing the previous frame at the edges; when it ends (even
  // without new geometry) repaint exactly.
  useEffect(() => useScene.subscribe((s, p) => { if (s.busy !== p.busy) schedule(); }), []);
  useEffect(schedule, [settings]);
  // Pans and zooms paint from a store subscription (coalesced to one frame by schedule); they
  // never re-render this component. Only the settled view and overlay layer follow it in React.
  const [settleView, setSettleView] = useState(() => useGraph.getState().view);
  useEffect(() => {
    let timer = 0;
    const off = useGraph.subscribe((s, previous) => {
      if (s.view === previous.view) return;
      schedule();
      setTrace(null);
      clearTimeout(timer);
      timer = window.setTimeout(() => setSettleView(useGraph.getState().view), 140);
    });
    // A view change between render and this effect would otherwise go unseen.
    if (useGraph.getState().view !== settleView) setSettleView(useGraph.getState().view);
    return () => { off(); clearTimeout(timer); };
  }, []);

  // Feature work follows the selection/document/settled view, independently of
  // progressive geometry uploads. A new tile must not cancel exact coordinates.
  const owner = selection.length === 1 ? selection[0] : null;
  const featureDocument = result?.mode === "2d" ? result.documentKey : undefined;
  const featureGraphs = result?.mode === "2d" ? [...result.rows].filter(([id, row]) => row.graph && result.doc.styles.get(id)?.owner === owner).map(([id]) => id).join() : "";
  const featureOwner = useRef<string | null>(null);
  useEffect(() => {
    // Another row's features must not linger while this row's are found; the
    // same row keeps its points until a new run has something to show.
    if (featureOwner.current !== owner) setKeyPoints([]);
    featureOwner.current = owner;
    const b = built.current, r = useScene.getState().result;
    if (!owner || !b || !r) return setKeyPoints([]);
    const ids = [...b.graphs.keys()].filter((id) => r.doc.styles.get(id) && !r.doc.styles.get(id)!.hidden);
    const mine = ids.filter((id) => r.doc.styles.get(id)!.owner === owner);
    if (!mine.length) return setKeyPoints([]);
    const v = settleView;
    const box = { x_min: v.xMin, x_max: v.xMax, y_min: v.yMin, y_max: v.yMax };
    const controller = new AbortController();
    const key = r.documentKey ?? "";
    const log = logAxes(useGraph.getState().settings);
    void resolveKeyPoints({ graphs: b.graphs, mine, others: ids.filter(id => !mine.includes(id)), bounds: box,
      sample: () => sampleKeyPointGeometry(key, mine, box, controller.signal, log),
      refine: queries => refineInView(key, queries, log, controller.signal),
      // An x-intercept needs y=0, and a y-intercept needs x=0.
      publish: points => setKeyPoints(points.filter(p =>
        !(log.y && p.kind === "x-intercept") && !(log.x && p.kind === "y-intercept"))),
      cancelled: () => controller.signal.aborted,
      yield: () => new Promise(resolve => requestAnimationFrame(() => resolve())),
    }).catch(() => {});
    return () => controller.abort();
  }, [owner, featureDocument, featureGraphs, settleView]);
  useEffect(() => { setPinned(null); }, [owner]);
  useEffect(() => { setTrace(null); }, [owner, featureDocument]);
  useEffect(schedule, [keyPoints, trace]);

  // ---- interaction --------------------------------------------------------
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const gesture = useRef<null | { kind: "pan" | "drag" | "pinch"; moved: boolean; start: { x: number; y: number }; view: View2D; drag?: DragTarget; dist?: number }>(null);

  type PointHit = { owner: string; id: string; index: number };
  type DragTarget =
    | { kind: "point"; row: ExpressionRow; x: string; y: string; prefix: string }
    | { kind: "cell"; table: string; ci: number; ri: number };
  /** Table points map back to data rows only while every cell in use is a plain number. */
  const tableTarget = (table: TableRow, hit: PointHit): DragTarget | null => {
    const ci = Number(/#p(\d+)$/.exec(hit.id)?.[1]);
    const xs = table.columns[0]?.values, ys = table.columns[ci]?.values;
    if (!table.drag || !xs || !ys) return null;
    const used: number[] = [];
    for (let i = 0; i < Math.max(xs.length, ys.length); i++) {
      const a = (xs[i] ?? "").trim(), b = (ys[i] ?? "").trim();
      if (!a || !b) continue;
      if (!isNumber(a) || !isNumber(b)) return null;
      used.push(i);
    }
    return used[hit.index] === undefined ? null : { kind: "cell", table: table.id, ci, ri: used[hit.index] };
  };
  const draggable = (hit: PointHit): DragTarget | null => {
    const row = useGraph.getState().rows.find((r) => r.id === hit.owner);
    if (row?.kind === "table") return tableTarget(row, hit);
    if (!row || row.kind !== "expression") return null;
    const parts = pointParts(row.latex);
    if (!parts) return null;
    const movable = (s: string) => isNumber(s) || !!sliderRow(s.trim());
    return movable(parts.x) || movable(parts.y) ? { kind: "point", row, ...parts } : null;
  };
  const sliderRow = (name: string) => useGraph.getState().rows.find((r) => r.kind === "expression" && sliderParts(r.latex)?.name === name) as ExpressionRow | undefined;

  /** Formatting uses numerical tolerance, independent of camera scale. */
  const keyText = (p: { x: number; y: number }) => {
    const coord = (n: number) => formatKeyCoordinate(n, settings.decimals, settings.angleMode === "radians");
    const r = realPoint(p, logAxes(settings));
    return `(${coord(r.x)}, ${coord(r.y)})`;
  };
  useEffect(() => {
    const refresh = (label: Label | null, hover = false): Label | null => {
      if (!label?.feature) return label;
      const candidates = keyPoints.filter(p => p.kind === label.feature!.kind && p.ids.join() === label.feature!.ids.join());
      // Early publications can omit an intercept that a later refinement confirms.
      if (!candidates.length) return hover ? label : null;
      const view = useGraph.getState().view;
      const distance = (p: Pt) => Math.hypot((p.x - label.x) / (view.xMax - view.xMin), (p.y - label.y) / (view.yMax - view.yMin));
      const point = candidates.reduce((a, b) => distance(a) <= distance(b) ? a : b);
      if (hover) {
        const t = transform(view);
        if (Math.hypot((point.x - label.x) * t.sx, (point.y - label.y) * t.sy) > 10) return label;
      }
      return { ...label, ...point, kind: POINT_LABELS[point.kind], text: keyText(point), feature: point };
    };
    setTrace(label => refresh(label, true)); setPinned(label => refresh(label));
  }, [keyPoints, settings.decimals, settings.angleMode]);

  const local = (e: { clientX: number; clientY: number }) => {
    const r = host.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };

  const nearest = (sx: number, sy: number, radius: number) => {
    const t = transform();
    return curveIndex.current?.nearest(toWorld(sx, sy, t), t.sx, t.sy, radius) ?? null;
  };
  /** The nearest point on a shader-drawn curve within `radius` px, found by
   * projecting the pointer onto each equation in the engine. Null when none is
   * that close, or when the document changed while the engine was answering. */
  const nearestExact = async (sx: number, sy: number, radius: number, signal: AbortSignal) => {
    const exact = built.current?.pick.exact, documentKey = useScene.getState().result?.documentKey;
    if (!exact?.length || !documentKey) return null;
    const t = transform(), pointer = toWorld(sx, sy, t);
    const points = await refineInView(documentKey, exact.map(({ id }) => ({ kind: "trace" as const, graph: id, ...pointer,
      window: radius / t.sx, window_y: radius / t.sy })), logAxes(useGraph.getState().settings), signal);
    if (signal.aborted || !points || useScene.getState().result?.documentKey !== documentKey) return null;
    let best: { d: number; p: Pt; id: string; owner: string } | null = null;
    for (let i = 0; i < points.length; i++) {
      const p = points[i];
      if (!p) continue;
      const d = Math.hypot((p.x - pointer.x) * t.sx, (p.y - pointer.y) * t.sy);
      if (d <= radius && (!best || d < best.d)) best = { d, p, ...exact[i] };
    }
    return best;
  };
  const nearestPoint = (sx: number, sy: number, includeHidden = false, radius = 12) => {
    const b = built.current;
    if (!b) return null;
    const t = transform();
    let best: (Built2D["pick"]["points"][number] & { d: number }) | null = null;
    for (const p of b.pick.points) {
      if (!includeHidden && !p.visibleMark) continue;
      const s = toScreen(p.p, t), d = Math.hypot(s.x - sx, s.y - sy);
      if (d < radius && (!best || d < best.d)) best = { ...p, d };
    }
    return best;
  };
  const nearestKey = (sx: number, sy: number) => {
    const t = transform();
    return nearestImportantPoint(keyRef.current, toWorld(sx, sy, t), t.sx, t.sy);
  };

  /** The action a point runs when clicked, if its row has one. */
  const clickOf = (owner: string) => {
    const row = useGraph.getState().rows.find((r) => r.id === owner);
    return row?.kind === "expression" && !row.hidePoints && !row.hidden && row.click?.trim() ? row.click : null;
  };
  const [clickError, setClickError] = useState<string | null>(null);
  useEffect(() => { if (clickError) { const t = window.setTimeout(() => setClickError(null), 4000); return () => clearTimeout(t); } }, [clickError]);

  const colorOf = (owner: string) => {
    const row = useGraph.getState().rows.find((r) => r.id === owner);
    return row && "color" in row ? `rgb(${rgb(row.color).map((c) => Math.round(c * 255)).join(",")})` : undefined;
  };

  const onPointerDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    traceRequest.current?.abort(); clickRequest.current?.abort();
    host.current!.setPointerCapture(e.pointerId);
    const p = local(e);
    pointers.current.set(e.pointerId, p);
    const v = useGraph.getState().view;
    if (pointers.current.size === 2) {
      const [a, b] = [...pointers.current.values()];
      gesture.current = { kind: "pinch", moved: true, start: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, view: v, dist: Math.hypot(a.x - b.x, a.y - b.y) };
      return;
    }
    const hit = nearestPoint(p.x, p.y);
    const drag = hit && draggable(hit);
    gesture.current = { kind: drag ? "drag" : "pan", moved: false, start: p, view: v, drag: drag ?? undefined };
    if (drag) host.current!.style.cursor = "grabbing";
  };

  const onPointerMove = (e: React.PointerEvent) => {
    traceRequest.current?.abort();
    const p = local(e);
    const g = gesture.current;
    if (!g) {
      // Hover: key point labels first, then curve trace.
      const key = nearestKey(p.x, p.y);
      if (key) return setTrace({ x: key.x, y: key.y, text: keyText(key), kind: POINT_LABELS[key.kind], feature: key });
      const hitPoint = nearestPoint(p.x, p.y, true);
      setHovered((h) => (hitPoint ? (h?.id === hitPoint.id && h.index === hitPoint.index ? h : { id: hitPoint.id, index: hitPoint.index }) : null));
      host.current!.style.cursor = !hitPoint?.visibleMark ? "" : clickOf(hitPoint.owner) ? "pointer" : draggable(hitPoint) ? "grab" : "";
      const hit = nearest(p.x, p.y, 10);
      const label = (h: { p: Pt; owner: string }): Label => {
        const r = realPoint(h.p, logAxes(settings));
        return { ...h.p, text: `(${fmt(r.x, settings.decimals)}, ${fmt(r.y, settings.decimals)})`, color: colorOf(h.owner) };
      };
      if (!built.current?.pick.exact.length) return setTrace(hit ? label(hit) : null);
      // Shader curves answer asynchronously. Until they do, keep the previous
      // label rather than blinking it off on every move along such a curve.
      if (hit) setTrace(label(hit));
      const request = new AbortController();
      traceRequest.current = request;
      void nearestExact(p.x, p.y, 10, request.signal).then(exact => {
        if (request.signal.aborted) return;
        const best = exact && (!hit || exact.d < hit.d) ? exact : hit;
        setTrace(best ? label(best) : null);
      }).catch(() => {});
      return;
    }
    if (!pointers.current.has(e.pointerId)) return;
    pointers.current.set(e.pointerId, p);
    if (g.kind === "pinch") {
      const [a, b] = [...pointers.current.values()];
      if (!a || !b) return;
      const d = Math.hypot(a.x - b.x, a.y - b.y), mid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
      zoomAt(g.view, g.start, g.dist! / d, mid);
      return;
    }
    if (!g.moved && Math.hypot(p.x - g.start.x, p.y - g.start.y) < 3) return;
    g.moved = true;
    setTrace(null);
    if (g.kind === "pan") {
      if (useGraph.getState().settings.lockViewport) return;
      const t = transform(g.view);
      const dx = (p.x - g.start.x) / t.sx, dy = (p.y - g.start.y) / t.sy;
      useGraph.getState().setView({ xMin: g.view.xMin - dx, xMax: g.view.xMax - dx, yMin: g.view.yMin + dy, yMax: g.view.yMax + dy });
    } else if (g.drag) dragTo(g.drag, toWorld(p.x, p.y));
  };

  const dragTo = (d: DragTarget, at: Pt) => {
    const t = transform(), s = useGraph.getState(), log = logAxes(s.settings);
    // Dragging writes real values; on a log axis a pixel is a fraction of the value.
    const w = realPoint(at, log);
    const upp = log.x ? w.x * Math.LN10 / t.sx : 1 / t.sx;
    const x = roundTo(w.x, upp), y = roundTo(w.y, log.y ? w.y * Math.LN10 / t.sy : 1 / t.sy);
    if (d.kind === "cell") {
      // Editing the cells refits any regression on the table as the point moves.
      const table = s.rows.find((r) => r.id === d.table);
      if (table?.kind !== "table") return;
      const columns = table.columns.map((c, i) => i !== 0 && i !== d.ci ? c : { ...c, values: c.values.map((v, ri) => (ri === d.ri ? (i === 0 ? x : y) : v)) });
      s.updateRow(table.id, { columns }, `drag:${table.id}`);
      return;
    }
    const sx = sliderRow(d.x.trim()), sy = sliderRow(d.y.trim());
    if (sx || sy) {
      const updates = new Map<string, string>();
      const setSlider = (row: ExpressionRow, value: number) => {
        const bounds = row.slider ?? DEFAULT_SLIDER;
        const display = sliderDisplay(value, bounds);
        updates.set(row.id, `${sliderParts(row.latex)!.name}=${display}`);
      };
      if (sx && sy && sx.id === sy.id) {
        // Minimize the distance in screen pixels to the diagonal x = y.
        const scale = Math.max(t.sx, t.sy);
        const wx = (t.sx / scale) ** 2, wy = (t.sy / scale) ** 2;
        setSlider(sx, w.x * (wx / (wx + wy)) + w.y * (wy / (wx + wy)));
      } else {
        if (sx) setSlider(sx, w.x);
        if (sy) setSlider(sy, w.y);
      }
      const nx = isNumber(d.x) ? x : d.x, ny = isNumber(d.y) ? y : d.y;
      if (nx !== d.x || ny !== d.y) updates.set(d.row.id, `${d.prefix}\\left(${nx},${ny}\\right)`);
      s.commit(({ rows }) => ({
        rows: rows.map(row => {
          const latex = updates.get(row.id);
          return row.kind === "expression" && latex !== undefined && latex !== row.latex ? { ...row, latex } : row;
        }),
      }), `drag:${d.row.id}`);
      return;
    }
    const nx = isNumber(d.x) ? x : d.x, ny = isNumber(d.y) ? y : d.y;
    s.updateRow(d.row.id, { latex: `${d.prefix}\\left(${nx},${ny}\\right)` }, `drag:${d.row.id}`);
  };

  const onPointerUp = (e: React.PointerEvent) => {
    const g = gesture.current;
    if (!pointers.current.delete(e.pointerId)) return;
    if (pointers.current.size > 0 && g?.kind === "pinch") {
      const [rest] = [...pointers.current.values()];
      gesture.current = { kind: "pan", moved: true, start: rest, view: useGraph.getState().view };
      return;
    }
    gesture.current = null;
    host.current!.style.cursor = "";
    if (!g || g.moved) return;
    // A click: a key point pins its label; a curve selects its row; empty paper clears.
    const p = local(e);
    const key = nearestKey(p.x, p.y);
    if (key) return setPinned({ x: key.x, y: key.y, text: keyText(key), kind: POINT_LABELS[key.kind], feature: key });
    // A clickable point runs its action instead of selecting its row.
    const target = nearestPoint(p.x, p.y), handler = target && clickOf(target.owner);
    if (handler) { setClickError(null); runClick(handler).catch((err) => setClickError(err instanceof Error ? err.message : String(err))); return; }
    const curve = nearest(p.x, p.y, 8);
    const choose = (exact: { d: number; owner: string } | null) => {
      const hit = exact && (!curve || exact.d < curve.d) ? exact : curve ?? target;
      const s = useGraph.getState();
      if (hit) s.select(hit.owner, "replace"); else s.clearSelection();
      setPinned(null);
    };
    if (!built.current?.pick.exact.length) return choose(null);
    const request = new AbortController();
    clickRequest.current = request;
    void nearestExact(p.x, p.y, 8, request.signal).then(exact => { if (!request.signal.aborted) choose(exact); },
      () => { if (!request.signal.aborted) choose(null); });
  };

  /** A canceled gesture clears state without acting: no click, no drag, no commit. */
  const onGestureCancel = (e: React.PointerEvent) => {
    if (!pointers.current.has(e.pointerId)) return;
    pointers.current.clear();
    gesture.current = null;
    host.current!.style.cursor = "";
  };

  const zoomAt = (from: View2D, at: { x: number; y: number }, factor: number, to = at) => {
    if (useGraph.getState().settings.lockViewport) return;
    const t = transform(from);
    const w = toWorld(at.x, at.y, t);
    const nw = (from.xMax - from.xMin) * factor, nh = (from.yMax - from.yMin) * factor;
    if (nw < 1e-9 || nw > 1e9) return;
    const fx = to.x / t.width, fy = to.y / t.height;
    useGraph.getState().setView({ xMin: w.x - nw * fx, xMax: w.x + nw * (1 - fx), yMin: w.y - nh * (1 - fy), yMax: w.y + nh * fy });
  };

  useEffect(() => {
    const el = host.current!;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      const dy = e.deltaMode === 1 ? e.deltaY * 30 : e.deltaY;
      zoomAt(useGraph.getState().view, { x: e.clientX - r.left, y: e.clientY - r.top }, Math.exp(dy * (e.ctrlKey ? 0.01 : 0.0018)));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  const zoomButton = (factor: number) => {
    const { width, height } = size.current;
    zoomAt(useGraph.getState().view, { x: width / 2, y: height / 2 }, factor);
  };
  const home = () => {
    // One lock rule for the camera: a locked viewport refuses every interactive change, while
    // typed bounds stay manual edits.
    if (useGraph.getState().settings.lockViewport) return;
    const { width, height } = size.current, settings = useGraph.getState().settings, start = defaultView(logAxes(settings));
    useGraph.getState().setView(squareUnits(settings) ? fitAspect(start, width, height) : start);
  };

  /** Frame the data: table points and plotted residuals, or every point when there are none. */
  const zoomFit = () => {
    const b = built.current;
    if (!b) return;
    const { rows, settings } = useGraph.getState(), lockAspect = squareUnits(settings);
    if (useGraph.getState().settings.lockViewport) return;
    const data = new Set(rows.flatMap((r) => r.kind === "table" ? [r.id] : r.kind === "expression" && r.regression?.residualsRow ? [r.regression.residualsRow] : []));
    const own = b.pick.points.filter((p) => data.has(p.owner)), pts = (own.length ? own : b.pick.points).map((p) => p.p)
      // Points a log axis cannot show are parked far off screen (OFF_AXIS in the engine).
      .filter((p) => Number.isFinite(p.x) && Number.isFinite(p.y) && (!settings.xLog || p.x > -1e5) && (!settings.yLog || p.y > -1e5));
    // Standalone points outside the sampled viewport are culled by the
    // renderer. Include their evaluated coordinates when fitting the graph.
    const scene = useScene.getState().result;
    if (!own.length && scene) {
      for (const [id, graph] of b.graphs) {
        if (scene.doc.styles.get(id)?.hidden || graph.points.length) continue;
        const value = scene.rows.get(id)?.value;
        if (value?.type !== "point" || !Array.isArray(value.value)) continue;
        const x = viewValue(!!settings.xLog, value.value[0]), y = viewValue(!!settings.yLog, value.value[1]);
        if (Number.isFinite(x) && Number.isFinite(y)) pts.push({ x, y });
      }
    }
    if (!pts.length) return;
    const lo = { x: Infinity, y: Infinity }, hi = { x: -Infinity, y: -Infinity };
    for (const p of pts) {
      lo.x = Math.min(lo.x, p.x); lo.y = Math.min(lo.y, p.y);
      hi.x = Math.max(hi.x, p.x); hi.y = Math.max(hi.y, p.y);
    }
    // A single point or a flat run of points still needs a window to land in.
    const padX = (hi.x - lo.x || Math.abs(lo.x) || 1) * 0.1, padY = (hi.y - lo.y || Math.abs(lo.y) || 1) * 0.1;
    const view = { xMin: lo.x - padX, xMax: hi.x + padX, yMin: lo.y - padY, yMax: hi.y + padY };
    const { width, height } = size.current;
    if (!lockAspect || !width || !height) return useGraph.getState().setView(view);
    // Square units: use the coarser of the two scales so neither axis is cropped.
    const unit = Math.max((view.xMax - view.xMin) / width, (view.yMax - view.yMin) / height);
    const cx = view.xMin + (view.xMax - view.xMin) / 2, cy = view.yMin + (view.yMax - view.yMin) / 2;
    useGraph.getState().setView({ xMin: cx - unit * width / 2, xMax: cx + unit * width / 2, yMin: cy - unit * height / 2, yMax: cy + unit * height / 2 });
  };

  /** Pan by a fraction of the visible width and height. */
  const panBy = (fx: number, fy: number) => {
    const { view, settings } = useGraph.getState();
    if (settings.lockViewport) return;
    const dx = (view.xMax - view.xMin) * fx, dy = (view.yMax - view.yMin) * fy;
    useGraph.getState().setView({ xMin: view.xMin + dx, xMax: view.xMax + dx, yMin: view.yMin + dy, yMax: view.yMax + dy });
  };
  /** With the graph focused, arrows pan (⇧ for bigger steps) and + and − zoom about the center. */
  const onKey = (e: React.KeyboardEvent) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const pan = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] } as Record<string, number[]>)[e.key];
    const step = e.shiftKey ? 0.5 : 0.1;
    if (pan) panBy(pan[0] * step, pan[1] * step);
    else if (e.key === "=" || e.key === "+") zoomButton(0.7);
    else if (e.key === "-") zoomButton(1 / 0.7);
    else return;
    e.preventDefault();
  };
  // The app-wide zoom shortcuts reach the mounted graph through these.
  const keys = useRef({ zoomButton, home, zoomFit });
  keys.current = { zoomButton, home, zoomFit };
  useEffect(() => {
    const off = [
      registerCommand("zoom-in", () => keys.current.zoomButton(0.7)),
      registerCommand("zoom-out", () => keys.current.zoomButton(1 / 0.7)),
      registerCommand("zoom-home", () => keys.current.home()),
      registerCommand("zoom-fit", () => keys.current.zoomFit()),
      registerCommand("focus-graph", () => host.current?.focus()),
    ];
    return () => off.forEach((f) => f());
  }, []);

  const labels = useMemo(() => [pinned, trace].filter(Boolean) as Label[], [pinned, trace]);
  // Rows with a label template label every point they draw.
  const pointLabels = useMemo(() => {
    const b = built.current;
    if (!b) return [];
    const labelled = new Map(plotRows.flatMap((r) => (r.kind === "expression" && r.label?.trim() && !r.hidden ? [[r.id, r] as const] : [])));
    if (!labelled.size) return [];
    const count = new Map<string, number>();
    // `${expr}` labels come resolved from the engine, matched to drawn points by position.
    const resolved = new Map<string, Map<string, string[]>>();
    const engineText = (owner: string, p: Pt) => {
      let byPoint = resolved.get(owner);
      if (!byPoint) {
        byPoint = new Map();
        for (const l of result?.rows.get(owner)?.labels ?? []) {
          const key = `${l.x},${l.y}`;
          byPoint.set(key, [...byPoint.get(key) ?? [], l.text]);
        }
        resolved.set(owner, byPoint);
      }
      return byPoint.get(`${p.x},${p.y}`)?.shift();
    };
    return b.pick.points.flatMap((p) => {
      const row = labelled.get(p.owner);
      if (!row) return [];
      const n = (count.get(p.owner) ?? 0) + 1;
      count.set(p.owner, n);
      const dynamic = row.label!.includes("${") ? engineText(p.owner, p.p) : undefined;
      if (row.labelOnHover && (hovered?.id !== p.id || hovered.index !== p.index)) return [];
      return [{ ...p.p, text: dynamic ?? formatPointLabel(row.label!, realPoint(p.p, logAxes(useGraph.getState().settings)), n - 1), row }];
    });
  }, [plotRows, builtSeq, hovered, result, settings.xLog, settings.yLog]);
  exportLabels.current = pointLabels.filter(l => !l.row.labelOnHover);
  const images = useMemo(() => imagePlacements(plotRows, result?.rows, settings.angleMode === "degrees"), [plotRows, result, settings.angleMode]);

  return (
    <div className="relative h-full w-full overflow-hidden bg-graph">
      <div
        ref={host}
        tabIndex={0}
        role="application"
        aria-label="Graph. Arrow keys pan; plus and minus zoom."
        onKeyDown={onKey}
        className="absolute inset-0 touch-none outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[var(--highlight)]"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onGestureCancel}
        onLostPointerCapture={onGestureCancel}
        onPointerLeave={() => { traceRequest.current?.abort(); setHovered(null); if (!gesture.current) setTrace(null); }}
        onDoubleClick={(e) => { const p = local(e); zoomAt(useGraph.getState().view, p, 0.5); }}
      >
        <canvas ref={gridCanvas} className="absolute inset-0 h-full w-full" />
        <Overlay part="back" size={size} images={images} pointLabels={pointLabels} labels={labels} />
        <canvas ref={glCanvas} className="absolute inset-0 h-full w-full" />
        <Overlay part="front" size={size} images={images} pointLabels={pointLabels} labels={labels} />
        <canvas ref={topCanvas} className="absolute inset-0 h-full w-full" />
        <Overlay part="labels" size={size} images={images} pointLabels={pointLabels} labels={labels} />
      </div>
      <ZoomControls onIn={() => zoomButton(0.7)} onOut={() => zoomButton(1 / 0.7)} onHome={home} onFit={zoomFit} locked={settings.lockViewport} />
      {clickError && <div role="alert" className="pointer-events-none absolute inset-x-0 bottom-3 text-center text-sm italic text-accent">{clickError}</div>}
      {glError && <div className="absolute inset-x-0 bottom-3 text-center text-sm italic text-accent">Graphs need WebGL2, which this browser does not provide ({glError}).</div>}
    </div>
  );
}

/** Circles about the origin at the grid step and rays every 15° (every 5° on minor lines
 *  when circles are far apart), as ellipses when the axes are scaled differently. */
function drawPolarGrid(ctx: CanvasRenderingContext2D, t: Transform, o: { x: number; y: number }, major: number, minor: number, showMinor: boolean, ink: string, faint: string, scale: number) {
  for (const group of polarGuides(t, o, major, minor, showMinor)) {
    ctx.beginPath();
    ctx.strokeStyle = group.minor ? faint : ink;
    ctx.lineWidth = scale;
    for (const r of group.radii) {
      ctx.moveTo(o.x + r * t.sx, o.y);
      ctx.ellipse(o.x, o.y, r * t.sx, r * t.sy, 0, 0, Math.PI * 2);
    }
    for (const [x, y, endX, endY] of group.rays) {
      ctx.moveTo(x, y);
      ctx.lineTo(endX, endY);
    }
    ctx.stroke();
  }
}

function labelPlacement(row: ExpressionRow): React.CSSProperties {
  const { size, x, y, dx, dy, angle } = pointLabelLayout(row);
  return { fontSize: size, lineHeight: 1.2, transformOrigin: "0 0",
    transform: `rotate(${angle}rad) translate(calc(${x * 100}% + ${dx}px), calc(${y * 100}% + ${dy}px))` };
}

export function ZoomControls({ onIn, onOut, onHome, onFit, locked, children }: { onIn: () => void; onOut: () => void; onHome: () => void; onFit?: () => void; locked?: boolean; children?: ReactNode }) {
  const btn = "grid h-8 w-8 place-items-center rounded-md text-muted hover:bg-hover hover:text-text disabled:opacity-35 disabled:hover:bg-transparent";
  const svg = { viewBox: "0 0 24 24", className: "h-[18px] w-[18px] fill-none stroke-current", strokeWidth: 1.5, strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
  return (
    <div className="plot-controls absolute right-3.5 top-3.5 flex flex-col rounded-[9px] border border-rule bg-paper/90 p-[3px] shadow-[0_1px_4px_rgb(0_0_0/0.06)]">
      <button className={btn} title={withKeys("Zoom in", "zoom-in")} aria-label="Zoom in" disabled={locked} onClick={onIn}><svg {...svg}><path d="M12 5v14M5 12h14" /></svg></button>
      <button className={btn} title={withKeys("Zoom out", "zoom-out")} aria-label="Zoom out" disabled={locked} onClick={onOut}><svg {...svg}><path d="M5 12h14" /></svg></button>
      <button className={btn} title={withKeys("Reset view", "zoom-home")} aria-label="Reset view" disabled={locked} onClick={onHome}><svg {...svg}><path d="M4 11 12 4l8 7" /><path d="M6 10v9h12v-9" /></svg></button>
      {onFit && <button className={btn} title={withKeys("Zoom fit", "zoom-fit")} aria-label="Zoom fit" disabled={locked} onClick={onFit}><svg {...svg}><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" /><circle cx="12" cy="12" r="2.2" /></svg></button>}
      {children}
    </div>
  );
}

type PointLabelItem = Pt & { text: string; row: ExpressionRow };
/** DOM overlays positioned from the view. Subscribing here keeps pan/zoom renders out of Plot2D. */
function Overlay({ part, size, images, pointLabels, labels }: { part: "back" | "front" | "labels"; size: { current: { width: number; height: number } }; images: ImagePlacement[]; pointLabels: PointLabelItem[]; labels: Label[] }) {
  const view = useGraph((s) => s.view);
  // Re-render when the panel resizes (the view alone does not change then, e.g. without lockAspect).
  useGraph((s) => s.graphSize);
  const { width, height } = size.current;
  if (!(width > 0)) return null;
  const sx = width / (view.xMax - view.xMin), sy = height / (view.yMax - view.yMin);
  const cx = view.xMin + (view.xMax - view.xMin) / 2, cy = view.yMin + (view.yMax - view.yMin) / 2;
  const toScreen = (p: Pt) => ({ x: width / 2 + (p.x - cx) * sx, y: height / 2 - (p.y - cy) * sy });
  const image = (im: ImagePlacement) => {
    const s = toScreen(im);
    const w = Math.abs(im.width) * sx, h = Math.abs(im.height) * sy;
    return (
      <img key={im.row.id} src={im.row.src} alt={im.row.name} draggable={false}
        className="pointer-events-none absolute max-w-none select-none"
        style={{ left: s.x - w / 2, top: s.y - h / 2, width: w, height: h, opacity: im.opacity,
          transform: `rotate(${-im.angle}rad) scale(${Math.sign(im.width)}, ${Math.sign(im.height)})` }} />
    );
  };
  if (part === "back") return <>{images.filter((im) => !im.row.foreground).map(image)}</>;
  if (part === "front") return <>{images.filter((im) => im.row.foreground).map(image)}</>;
  return (
    <>
      {pointLabels.map((l, i) => {
        const s = toScreen(l);
        if (s.x < -50 || s.y < -20 || s.x > width + 50 || s.y > height + 20) return null;
        return (
          <div key={`p${i}`} className="pointer-events-none absolute whitespace-nowrap text-text"
            style={{ left: s.x, top: s.y, ...labelPlacement(l.row), textShadow: l.row.labelNoOutline ? undefined : "0 0 3px var(--graph), 0 0 3px var(--graph), 0 0 6px var(--graph)" }}>{l.text}</div>
        );
      })}
      {labels.map((l, i) => {
        const s = toScreen(l);
        const flip = s.x > width - 170;
        return (
          <div key={i} className="pointer-events-none absolute whitespace-nowrap text-[15px] text-text"
            style={{ left: flip ? undefined : s.x + 10, right: flip ? width - s.x + 10 : undefined, top: s.y - 26, textShadow: "0 0 3px var(--graph), 0 0 3px var(--graph), 0 0 6px var(--graph)" }}>
            {l.text}{l.kind ? <i className="ml-1.5 text-muted">{l.kind}</i> : null}
          </div>
        );
      })}
    </>
  );
}
