import { axisArrows, quadrantClip, type ExportPointLabel } from "./guides";
import { axisCaptions, NAME_SIZE, NUMBER_SIZE, type Caption, type Rect } from "./captions";
import { fitPoints, fitView } from "./fit";
import { traceNumber } from "./ticks";
import { postNotice } from "../lib/notice";
import { useEffect, useMemo, useRef, useState } from "react";
import { nearestImportantPoint, POINT_LABELS, type GraphPoint } from "../lib/points";
import { formatKeyCoordinate, formatPointLabel } from "../lib/format";
import type { Pt } from "../lib/types";
import { disableExpressionShaders, refineKeyPoints, sampleKeyPointGeometry, useScene, type KeyPointQuery } from "../engine/scene";
import { resolveKeyPoints } from "../engine/features";
import { sliderDisplay } from "../state/sliders";
import { useGraph } from "../state/store";
import { containAspect, DEFAULT_VIEW, DEFAULT_SLIDER, PROJECTOR_SCALE, type ExpressionRow, type TableRow, type View2D } from "../state/model";
import { onThemeChange, rgb, themeVar } from "./colors";
import { Renderer2D } from "./renderers/2d";
import type { Transform } from "./types";
import { build2D, setPreview, type Built2D } from "./layers";
import { axisTicks, defaultView, logAxes, realPoint, realValue, squareUnits, viewValue, type LogAxes } from "./axes";
import { isNumber, pointParts, roundTo, sliderParts } from "./points";
import { CurveIndex } from "./curves";
import { registerPlot } from "./exporter";
import { watchPixelRatio } from "./dpr";
import { replaceLost } from "./recover";
import { pixelRatio } from "./scale";
import { runClick } from "../engine/actions";
import { imagePlacements } from "./images";
import { forgetWidths, GridTracker, nearRoundingTie, textWidth } from "./grid";
import { useShallow } from "zustand/react/shallow";
import { registerCommand } from "../lib/shortcuts";
import { canZoom, fitAspect, ZOOM_STEP, zoomBlocked } from "./aspect";
import { drawPolarGrid } from "./polar";
import { ZoomControls } from "./Zoom";
import { type Label, Overlay } from "./Overlay";
import { TRACE_STEPS, nearestIndex, nearestStep, neighbourKey, plainLatex, spokenPoint, stepIndex, summarize, tracePath } from "./access";

/** How long a shader may compile before the coarse curve standing in for it is replaced by a finer one. */
const PREVIEW_AFTER_MS = 120;
/** How far a finger may stray from the curve it traces, in pixels. */
const TRACE_REACH = 90;
/** Safari can report one trackpad pinch as gesture events and as ctrl+wheel: the wheel is ignored this long after a gesture event. */
const PINCH_TAIL_MS = 120;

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

const captionFont = (name: boolean, scale: number) => `${name ? "italic " : ""}${(name ? NAME_SIZE : NUMBER_SIZE) * scale}px 'Latin Modern'`;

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
  /** Counts the canvases made: a lost WebGL context the browser does not restore needs a new one. */
  const [canvasKey, setCanvasKey] = useState(0);
  const [trace, setTrace] = useState<Label | null>(null);
  const [pinned, setPinned] = useState<Label | null>(null);
  /** The point under the pointer, for labels shown only on hover. */
  const [hovered, setHovered] = useState<{ id: string; index: number } | null>(null);
  const [keyPoints, setKeyPoints] = useState<GraphPoint[]>([]);
  const keyRef = useRef<GraphPoint[]>([]);
  keyRef.current = keyPoints;
  const traceRef = useRef<Label | null>(null);
  /** Keyboard trace along the selected curve, and what a screen reader is told about it. */
  const walk = useRef<{ path: Pt[]; index: number; at: Pt } | null>(null);
  /** A tap has just shown coordinates and selected another row. */
  const tapped = useRef(false);
  const [announcement, setAnnouncement] = useState("");
  /** The zoom buttons, which cover part of the graph; null when they are hidden. */
  const controls = useRef<Rect | null>(null);
  const exportLabels = useRef<ExportPointLabel[]>([]);
  const traceRequest = useRef<AbortController | null>(null);
  const clickRequest = useRef<AbortController | null>(null);
  traceRef.current = trace;

  const settings = useGraph((s) => s.settings);
  const selection = useGraph((s) => s.selection);
  // Only rows that shape the overlay: point labels and images (folders hide images).
  const plotRows = useGraph(useShallow((s) => s.rows.filter((r) => r.kind === "image" || r.kind === "folder" || (r.kind === "expression" && !!r.label?.trim()))));
  const result = useScene((s) => s.result);
  const canZoomIn = useGraph((s) => canZoom(s.view, true)), canZoomOut = useGraph((s) => canZoom(s.view, false));

  const transform = (v: View2D = useGraph.getState().view): Transform => {
    const { width, height } = size.current;
    return { cx: v.xMin + (v.xMax - v.xMin) / 2, cy: v.yMin + (v.yMax - v.yMin) / 2, sx: width / (v.xMax - v.xMin), sy: height / (v.yMax - v.yMin), width, height, dpr: pixelRatio() };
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
      drawGrid(t, force, force);
      // A frame with placeholders is not final: the next paint must draw it again.
      const complete = renderer.current?.draw(t, useScene.getState().busy) ?? true;
      if (renderer.current?.compiling.length) sharpen(renderer.current.compiling);
      lastPaint.current = complete ? signature : [];
      drawTop(t);
      return complete;
    }
    drawTop(t);
    return true;
  };

  /** The curve that stands in for a compiling shader is sampled coarsely. When compiling takes long enough to
   *  be seen, sample it again finely, once for each scene. */
  const sharpened = useRef<{ result: unknown; timer: number } | null>(null);
  const sharpen = (ids: string[]) => {
    const r = useScene.getState().result;
    if (!r || sharpened.current?.result === r) return;
    clearTimeout(sharpened.current?.timer);
    const current = () => useScene.getState().result === r && !!renderer.current?.compiling.length;
    sharpened.current = { result: r, timer: window.setTimeout(() => {
      if (!current()) return;
      void sampleKeyPointGeometry(r.documentKey ?? "", ids, r.bounds, undefined, logAxes(useGraph.getState().settings)).then((rows) => {
        if (!current()) return;
        for (const row of rows) { const coarse = r.rows.get(row.id)?.graph; if (row.graph && coarse) setPreview(coarse, row.graph); }
        rebuild();
      }).catch(() => {});
    }, PREVIEW_AFTER_MS) };
  };

  /** What the grid canvas currently shows, so a pure pan can reuse it (see grid.ts). */
  const gridState = useRef(new GridTracker());
  const themeEpoch = useRef(0);
  const settleTimer = useRef(0);

  /** `whole` draws the numbers under the zoom buttons too, which a picture of the graph does not have. */
  const drawGrid = (t: Transform, force = false, whole = false) => {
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
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    const captions = axisCaptions({ settings: s, width, height, scale, log, x: sx, y: sy, origin: o, avoid: whole ? null : controls.current,
      toX: (x) => toScreen({ x, y: 0 }, t).x, toY: (y) => toScreen({ x: 0, y }, t).y,
      measure: (text, name) => { ctx.font = captionFont(name, scale); return textWidth(ctx, text); } });
    const key = [t.sx, t.sy, width, height, dpr, s, themeEpoch.current, captions.key];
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
        ctx.font = captionFont(false, scale);
        let ext = 0;
        const tick = (label: string | null) => { if (label) ext = Math.max(ext, textWidth(ctx, label) / 2); };
        for (const x of sx.major) tick(sx.label(x));
        for (const y of sy.major) tick(sy.label(y));
        ctx.font = captionFont(true, scale);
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
    ctx.strokeStyle = v("--graph");
    ctx.lineWidth = 4;
    ctx.lineJoin = "round";
    const write = (list: Caption[], name: boolean, color: string) => {
      ctx.font = captionFont(name, scale);
      ctx.fillStyle = color;
      for (const c of list) {
        ctx.textAlign = c.align; ctx.textBaseline = c.baseline;
        ctx.strokeText(c.text, c.x, c.y); ctx.fillText(c.text, c.x, c.y);
      }
    };
    write(captions.numbers, false, v("--muted"));
    write(captions.names, true, v("--text"));
    ctx.restore();
    gridState.current.commit(key, t.cx, t.cy, rigid);
    // The shifted bitmap equals a fresh draw up to float noise in label phase; once the view
    // rests, repaint the grid in full so the final picture is exactly a fresh draw.
    if (timer === "arm" || whole) settleTimer.current = window.setTimeout(() => { const n = transform(); if (n.width && n.height) drawGrid(n, true); }, 150);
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
    const stopWatching = replaceLost(canvas, () => setCanvasKey((n) => n + 1));
    if (canvasKey) restored(); else setup();
    const ro = new ResizeObserver(([entry]) => {
      placeControls();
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
    const buttons = host.current!.parentElement!.querySelector(".plot-controls");
    const placeControls = () => {
      const b = buttons?.getBoundingClientRect(), r = host.current?.getBoundingClientRect();
      controls.current = b && r && b.width ? { x: b.left - r.left, y: b.top - r.top, w: b.width, h: b.height } : null;
    };
    const watchControls = new ResizeObserver(() => { placeControls(); lastPaint.current = []; schedule(); });
    if (buttons) watchControls.observe(buttons);
    const fontsIn = () => { forgetWidths(); themeEpoch.current++; lastPaint.current = []; schedule(); };
    document.fonts?.addEventListener?.("loadingdone", fontsIn);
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
      traceRequest.current?.abort(); clickRequest.current?.abort(); stopWatching(); ro.disconnect(); watchControls.disconnect(); document.fonts?.removeEventListener?.("loadingdone", fontsIn); clearTimeout(sharpened.current?.timer); stopDpr(); off(); unregister(); cancelAnimationFrame(frame.current); frame.current = 0; clearTimeout(settleTimer.current); renderer.current?.dispose(); renderer.current = null; };
  }, [canvasKey]);

  const rebuild = () => {
    traceRequest.current?.abort();
    // A refined tile replaces the curve geometry, but exact feature labels are
    // already tied to the selected document and should survive its redraws.
    setTrace(previous => previous?.feature ? previous : null);
    const r = useScene.getState().result;
    if (!r || r.mode !== "2d" || !renderer.current) return;
    const b = build2D(r, useGraph.getState().rows, useGraph.getState().settings.projector ? PROJECTOR_SCALE : 1, logAxes(useGraph.getState().settings));
    built.current = b;
    curveIndex.current = new CurveIndex(b.pick.curves, r.bounds);
    revision.current++;
    setBuiltSeq((n) => n + 1);
    // A dragged point keeps its coordinates beside it.
    const held = gesture.current;
    if (held?.kind === "drag" && held.moved && held.hit) {
      const p = b.pick.points.find((q) => q.id === held.hit!.id && q.index === held.hit!.index);
      if (p) setTrace(pointLabel(p, held.touch));
    }
    const t = transform();
    renderer.current.setLayers(b.layers, { x: (r.bounds.x_min + r.bounds.x_max) / 2, y: (r.bounds.y_min + r.bounds.y_max) / 2 }, t.sx || 1,
      { bounds: r.bounds, sy: t.sy || 1 });
    schedule();
  };
  useEffect(rebuild, [settings.projector]);
  // A pending scene may have been showing the previous frame at the edges; when it ends (even
  // without new geometry) repaint exactly.
  useEffect(() => useScene.subscribe((s, p) => {
    // Straight from the store, not from an effect on `result`: a run of refined tiles would make an effect that
    // sets state for each one, which React takes for an endless update.
    if (s.result !== p.result) rebuild();
    if (s.busy !== p.busy) schedule();
  }), []);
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
  useEffect(() => {
    // The tap that selected this row also asked for its coordinates.
    if (tapped.current) tapped.current = false; else setTrace(null);
    walk.current = null;
  }, [owner, featureDocument]);
  useEffect(schedule, [keyPoints, trace]);
  // The path a keyboard trace walks is cut to the view, so a new view or finer curve needs a new one.
  useEffect(() => {
    const w = walk.current, curve = w && selectedCurve();
    if (!w || !curve) return;
    w.path = curve.path;
    if (!w.path.length) return setTrace(null);
    w.index = nearestStep(w.path, w.at, settleView);
    if (traceRef.current?.feature) return;
    const seen = w.at.x >= settleView.xMin && w.at.x <= settleView.xMax && w.at.y >= settleView.yMin && w.at.y <= settleView.yMax;
    if (!seen) w.at = w.path[w.index];
    setTrace({ ...w.at, text: traceText(w.at), color: colorOf(owner!) });
  }, [settleView, builtSeq]);

  // ---- interaction --------------------------------------------------------
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const gesture = useRef<null | { kind: "pan" | "drag" | "pinch" | "trace"; moved: boolean; start: { x: number; y: number }; view: View2D; drag?: DragTarget; dist?: number;
    /** The dragged point, and what the document held before, for Escape. */
    hit?: PointHit; touch?: boolean; before?: Pick<ReturnType<typeof useGraph.getState>, "rows" | "past" | "future"> }>(null);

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
  const sliderRow = (name: string) => {
    const { rows, settings } = useGraph.getState();
    return rows.find((r) => r.kind === "expression" && sliderParts(r.latex, settings.decimalComma)?.name === name) as ExpressionRow | undefined;
  };

  /** Formatting uses numerical tolerance, independent of camera scale. */
  const keyText = (p: { x: number; y: number }) => {
    const coord = (n: number) => formatKeyCoordinate(n, settings.decimals, settings.angleMode === "radians");
    const r = realPoint(p, logAxes(settings));
    return `(${coord(r.x)}, ${coord(r.y)})`;
  };
  /** Coordinates read off a curve or a point, to the pixel. */
  const traceText = (p: Pt) => {
    const s = useGraph.getState().settings, log = logAxes(s), r = realPoint(p, log), t = transform();
    return `(${traceNumber(r.x, log.x ? r.x * Math.LN10 / t.sx : 1 / t.sx, s.decimals)}, ${traceNumber(r.y, log.y ? r.y * Math.LN10 / t.sy : 1 / t.sy, s.decimals)})`;
  };
  /** The coordinates of a plotted point, unless its row labels it already. */
  const pointLabel = (hit: { p: Pt; owner: string; visibleMark: boolean }, lift = false): Label | null => {
    const row = useGraph.getState().rows.find((r) => r.id === hit.owner);
    if (!hit.visibleMark || (row?.kind === "expression" && row.label?.trim())) return null;
    return { x: hit.p.x, y: hit.p.y, text: traceText(hit.p), color: colorOf(hit.owner), lift };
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
  const nearestExact = async (sx: number, sy: number, radius: number, signal: AbortSignal, only?: string) => {
    const exact = built.current?.pick.exact.filter((e) => only === undefined || e.owner === only), documentKey = useScene.getState().result?.documentKey;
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

  /** The label for a place on a curve. */
  const curveLabel = (h: { p: Pt; owner: string }, lift = false): Label => ({ ...h.p, text: traceText(h.p), color: colorOf(h.owner), lift });
  /** A finger on the selected curve reads it off as it moves, instead of panning. */
  const traceUnder = (p: { x: number; y: number }, row: string) => {
    const t = transform();
    const hit = curveIndex.current?.nearest(toWorld(p.x, p.y, t), t.sx, t.sy, TRACE_REACH, row);
    if (hit) return setTrace(curveLabel(hit, true));
    traceRequest.current?.abort();
    const request = traceRequest.current = new AbortController();
    void nearestExact(p.x, p.y, TRACE_REACH, request.signal, row).then((exact) => { if (exact && !request.signal.aborted) setTrace(curveLabel(exact, true)); }).catch(() => {});
  };

  /** Escape puts a dragged point back, as if it had not been touched. */
  const cancelDrag = () => {
    const g = gesture.current;
    if (g?.kind !== "drag" || !g.before) return false;
    gesture.current = null;
    host.current!.style.cursor = "";
    setTrace(null);
    if (!g.moved || !g.drag) return true;
    const { rows, past, future } = g.before;
    const ids = new Set(g.drag.kind === "cell" ? [g.drag.table] : [g.drag.row.id, sliderRow(g.drag.x.trim())?.id, sliderRow(g.drag.y.trim())?.id]);
    const old = new Map(rows.filter((r) => ids.has(r.id)).map((r) => [r.id, r]));
    useGraph.setState((s) => ({ rows: s.rows.map((r) => old.get(r.id) ?? r), lastEdit: null,
      // The drag was one step of history, and leaves none.
      ...(s.past.at(-1)?.rows === rows && { past, future }) }));
    return true;
  };
  useEffect(() => {
    // Ahead of the app's own shortcuts, where Escape clears the selection.
    const escape = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !cancelDrag()) return;
      e.preventDefault(); e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", escape, true);
    return () => window.removeEventListener("keydown", escape, true);
  }, []);

  const onPointerDown = (e: React.PointerEvent) => {
    // A third touch (a resting palm) must not take over a two-finger gesture.
    if (e.button !== 0 || pointers.current.size >= 2) return;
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
    const touch = e.pointerType === "touch";
    if (touch) setHovered(null);
    const hit = nearestPoint(p.x, p.y);
    const drag = hit && draggable(hit);
    const { rows, past, future, selection: [chosen, ...others] } = useGraph.getState();
    const onSelected = touch && !drag && chosen !== undefined && !others.length && curveIndex.current?.nearest(toWorld(p.x, p.y), transform().sx, transform().sy, 14, chosen);
    gesture.current = { kind: drag ? "drag" : onSelected ? "trace" : "pan", moved: false, start: p, view: v, drag: drag ?? undefined, touch,
      ...(drag && { hit, before: { rows, past, future } }) };
    if (drag) host.current!.style.cursor = "grabbing";
  };

  const onPointerMove = (e: React.PointerEvent) => {
    traceRequest.current?.abort();
    const p = local(e);
    const g = gesture.current;
    if (!g) {
      // Hover: key point labels first, then curve trace.
      const key = nearestKey(p.x, p.y);
      const hitPoint = nearestPoint(p.x, p.y, true);
      setHovered((h) => (hitPoint ? (h?.id === hitPoint.id && h.index === hitPoint.index ? h : { id: hitPoint.id, index: hitPoint.index }) : null));
      host.current!.style.cursor = !hitPoint?.visibleMark ? "" : clickOf(hitPoint.owner) ? "pointer" : draggable(hitPoint) ? "grab" : "";
      const own = hitPoint && pointLabel(hitPoint);
      if (key) return setTrace({ x: key.x, y: key.y, text: keyText(key), kind: POINT_LABELS[key.kind], feature: key, below: !!hitPoint && !own });
      // The point the pointer is on answers before a curve that passes under it.
      if (hitPoint?.visibleMark) return setTrace(own);
      const hit = nearest(p.x, p.y, 10), label = curveLabel;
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
    if (g.kind === "trace") return traceUnder(p, useGraph.getState().selection[0]);
    if (g.kind !== "drag") setTrace(null);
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
        updates.set(row.id, `${sliderParts(row.latex, s.settings.decimalComma)!.name}=${display}`);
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
    const p = local(e), touch = e.pointerType === "touch";
    const key = nearestKey(p.x, p.y);
    const target = nearestPoint(p.x, p.y, false, touch ? 18 : 12), handler = target && clickOf(target.owner);
    if (touch) {
      // A finger has no hover: a tap shows what hovering would.
      setHovered(target ? { id: target.id, index: target.index } : null);
      setTrace(target && !key ? pointLabel(target) : null);
    }
    // A plotted point under a key point of another row can still be picked.
    const under = target && target.d <= 9 && (handler || !useGraph.getState().selection.includes(target.owner));
    if (key && !under) return setPinned({ x: key.x, y: key.y, text: keyText(key), kind: POINT_LABELS[key.kind], feature: key });
    // A clickable point runs its action instead of selecting its row.
    if (handler) { setClickError(null); runClick(handler).catch((err) => setClickError(err instanceof Error ? err.message : String(err))); return; }
    const curve = nearest(p.x, p.y, touch ? 14 : 8);
    const choose = (exact: { d: number; p: Pt; owner: string } | null) => {
      const line = exact && (!curve || exact.d < curve.d) ? exact : curve;
      // A point lies on top of a curve through it, and answers for its own mark.
      const hit = target && (target.d <= 8 || !line || target.d <= line.d) ? target : line;
      if (touch && line && hit === line) setTrace(curveLabel(line, true));
      const s = useGraph.getState();
      tapped.current = touch && !!hit && (s.selection.length !== 1 || s.selection[0] !== hit.owner);
      if (hit) s.showRow(hit.owner); else s.clearSelection();
      setPinned(null);
    };
    if (!built.current?.pick.exact.length) return choose(null);
    const request = new AbortController();
    clickRequest.current = request;
    void nearestExact(p.x, p.y, touch ? 14 : 8, request.signal).then(exact => { if (!request.signal.aborted) choose(exact); },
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
    if (zoomBlocked(nw, factor)) return;
    const fx = to.x / t.width, fy = to.y / t.height;
    useGraph.getState().setView({ xMin: w.x - nw * fx, xMax: w.x + nw * (1 - fx), yMin: w.y - nh * (1 - fy), yMax: w.y + nh * fy });
  };

  useEffect(() => {
    const el = host.current!;
    // A pan or a drag goes on from the zoomed view, not from the one it began in.
    const carryOn = () => {
      const g = gesture.current, [at] = pointers.current.values();
      if (g?.kind === "pan" && g.moved && at) { g.view = useGraph.getState().view; g.start = at; }
    };
    // Safari reports a trackpad pinch as gesture events with a running scale. A pinch on a touch screen raises
    // them too, but there the two pointers already zoom.
    let pinch: number | null = null, pinchedAt = -Infinity;
    const pinching = (event: Event) => {
      event.preventDefault();
      const e = event as Event & { scale: number; clientX: number; clientY: number };
      if (pointers.current.size > 1 || !(e.scale > 0)) { pinch = null; return; }
      pinchedAt = performance.now();
      if (e.type === "gestureend") { pinch = null; return; }
      if (e.type === "gesturechange" && pinch !== null) {
        const r = el.getBoundingClientRect();
        zoomAt(useGraph.getState().view, { x: e.clientX - r.left, y: e.clientY - r.top }, pinch / e.scale);
        carryOn();
      }
      pinch = e.scale;
    };
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      if (e.ctrlKey && (pinch !== null || performance.now() - pinchedAt < PINCH_TAIL_MS)) return;
      const r = el.getBoundingClientRect();
      const dy = e.deltaMode === 1 ? e.deltaY * 30 : e.deltaY;
      zoomAt(useGraph.getState().view, { x: e.clientX - r.left, y: e.clientY - r.top }, Math.exp(dy * (e.ctrlKey ? 0.01 : 0.0018)));
      carryOn();
    };
    const gestures = ["gesturestart", "gesturechange", "gestureend"];
    el.addEventListener("wheel", wheel, { passive: false });
    for (const type of gestures) el.addEventListener(type, pinching, { passive: false });
    return () => { el.removeEventListener("wheel", wheel); for (const type of gestures) el.removeEventListener(type, pinching); };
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

  /** Frame the data: tables, residuals and statistical plots, or every point when there are none. */
  const zoomFit = () => {
    const { rows, settings } = useGraph.getState(), scene = useScene.getState().result, { width, height } = size.current;
    if (settings.lockViewport || scene?.mode !== "2d") return;
    const view = fitView(fitPoints(scene, rows, logAxes(settings)), width, height, squareUnits(settings));
    if (view) useGraph.getState().setView(view);
    else postNotice("Nothing to fit. Zoom fit frames points, tables and plots, and this graph shows none.");
  };

  /** Pan by a fraction of the visible width and height. */
  const panBy = (fx: number, fy: number) => {
    const { view, settings } = useGraph.getState();
    if (settings.lockViewport) return;
    const dx = (view.xMax - view.xMin) * fx, dy = (view.yMax - view.yMin) * fy;
    useGraph.getState().setView({ xMin: view.xMin + dx, xMax: view.xMax + dx, yMin: view.yMin + dy, yMax: view.yMax + dy });
  };
  /** The selected row's drawn curves in view, as a path to walk along, with its spoken name. */
  const selectedCurve = () => {
    const b = built.current, r = useScene.getState().result, row = useGraph.getState().rows.find(x => x.id === owner);
    if (!b || !r || !owner || row?.kind !== "expression") return null;
    const graphs = [...b.graphs].filter(([id]) => { const st = r.doc.styles.get(id); return st && !st.hidden && st.owner === owner; }).map(([, g]) => g);
    const v = useGraph.getState().view, box = { x_min: v.xMin, x_max: v.xMax, y_min: v.yMin, y_max: v.yMax };
    return { path: tracePath(graphs, box), box, name: plainLatex(row.latex) || "Empty row" };
  };
  const announce = (text: string) => setAnnouncement(prev => text + (prev.endsWith("\u200b") ? "" : "\u200b"));
  // Enough places to tell one pixel from the next, however far in the view is.
  const pixel = Math.min(settleView.xMax - settleView.xMin, settleView.yMax - settleView.yMin) / Math.max(1, size.current.height);
  const spokenFormat = { decimals: Math.max(settings.decimals, Math.min(15, Math.ceil(-Math.log10(pixel)))), radians: settings.angleMode === "radians" };
  const mineKeys = () => keyPoints.filter(p => p.ids.some(id => useScene.getState().result?.doc.styles.get(id)?.owner === owner));
  /** Put the trace dot at `p`, and say where it is, naming a key point when it sits on one. */
  const traceTo = (p: Pt, key?: GraphPoint | null) => {
    if (walk.current) walk.current.at = p;
    const named = key ?? mineKeys().find(k => Math.hypot((k.x - p.x) / (settleView.xMax - settleView.xMin), (k.y - p.y) / (settleView.yMax - settleView.yMin)) < 1 / (2 * TRACE_STEPS));
    // On a key point the exact coordinates are the point's own, not the nearby sample's.
    const at = named ? { x: named.x, y: named.y } : p, r = realPoint(at, logAxes(settings));
    setTrace({ ...at, text: named ? keyText(at) : traceText(at), kind: named ? POINT_LABELS[named.kind] : undefined, color: colorOf(owner!), feature: named ?? undefined });
    announce(`${named ? POINT_LABELS[named.kind] + ", " : ""}${spokenPoint(r, spokenFormat)}`);
  };
  /** T starts and ends a keyboard trace of the selected curve; S describes it. In a trace, left and right step
   *  along the curve (shift for bigger steps), up and down jump to the next key point, Home and End go to its ends. */
  const keyTrace = (e: React.KeyboardEvent) => {
    const k = e.key.toLowerCase(), w = walk.current;
    if (k === "t" || (w && k === "escape")) {
      if (w) { walk.current = null; setTrace(null); announce("Trace off."); return true; }
      const curve = selectedCurve();
      if (!owner) { announce("Select one expression to trace its curve."); return true; }
      if (!curve?.path.length) { announce("This curve cannot be traced with the keyboard."); return true; }
      const v = useGraph.getState().view, index = nearestIndex(curve.path, (v.xMin + v.xMax) / 2);
      walk.current = { path: curve.path, index, at: curve.path[index] };
      announce(`Tracing ${curve.name}. Left and right arrows move along the curve, up and down jump to key points, Escape stops.`);
      traceTo(curve.path[index]);
      return true;
    }
    if (k === "s") {
      const curve = selectedCurve();
      if (!owner || !curve) announce("Select one expression to describe its curve.");
      else announce(summarize({ name: curve.name, path: curve.path, keyPoints: mineKeys(), format: spokenFormat }));
      return true;
    }
    if (!w) return false;
    const big = e.shiftKey ? 5 : 1;
    if (!w.path.length && /^(?:Arrow|Home|End)/.test(e.key)) { announce("The curve is out of view."); return true; }
    if (e.key === "ArrowLeft" || e.key === "ArrowRight" || e.key === "Home" || e.key === "End") {
      const to = e.key === "Home" ? 0 : e.key === "End" ? w.path.length - 1 : stepIndex(w.path, w.index, (e.key === "ArrowRight" ? 1 : -1) * big);
      if (to === w.index && e.key.startsWith("Arrow")) announce(e.key === "ArrowRight" ? "End of the curve in view." : "Start of the curve in view.");
      else { w.index = to; traceTo(w.path[to]); }
      return true;
    }
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const key = neighbourKey(mineKeys(), w.path[w.index].x, e.key === "ArrowUp" ? 1 : -1);
      if (!key) announce("No more key points in that direction.");
      else { w.index = nearestIndex(w.path, key.x); traceTo(key, key); }
      return true;
    }
    return false;
  };
  /** With the graph focused, arrows pan (⇧ for bigger steps) and + and − zoom about the center. */
  const onKey = (e: React.KeyboardEvent) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    if (keyTrace(e)) { e.preventDefault(); return; }
    const pan = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] } as Record<string, number[]>)[e.key];
    const step = e.shiftKey ? 0.5 : 0.1;
    if (pan) panBy(pan[0] * step, pan[1] * step);
    else if (e.key === "=" || e.key === "+") zoomButton(ZOOM_STEP);
    else if (e.key === "-") zoomButton(1 / ZOOM_STEP);
    else return;
    e.preventDefault();
  };
  // The app-wide zoom shortcuts reach the mounted graph through these.
  const keys = useRef({ zoomButton, home, zoomFit });
  keys.current = { zoomButton, home, zoomFit };
  useEffect(() => {
    const off = [
      registerCommand("zoom-in", () => keys.current.zoomButton(ZOOM_STEP)),
      registerCommand("zoom-out", () => keys.current.zoomButton(1 / ZOOM_STEP)),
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
        aria-label="Graph. Arrow keys pan; plus and minus zoom. With one expression selected, T traces its curve and S describes it."
        onKeyDown={onKey}
        className="group absolute inset-0 touch-none outline-none"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onGestureCancel}
        onLostPointerCapture={onGestureCancel}
        onPointerLeave={(e) => { if (e.pointerType === "touch") return; traceRequest.current?.abort(); setHovered(null); if (!gesture.current) setTrace(null); }}
        onDoubleClick={(e) => { const p = local(e); zoomAt(useGraph.getState().view, p, 0.5); }}
      >
        <canvas ref={gridCanvas} className="absolute inset-0 h-full w-full" />
        <Overlay part="back" size={size} images={images} pointLabels={pointLabels} labels={labels} />
        <canvas key={canvasKey} ref={glCanvas} className="absolute inset-0 h-full w-full" />
        <Overlay part="front" size={size} images={images} pointLabels={pointLabels} labels={labels} />
        <canvas ref={topCanvas} className="absolute inset-0 h-full w-full" />
        <Overlay part="labels" size={size} controls={controls} images={images} pointLabels={pointLabels} labels={labels} />
        {/* Over the canvases, which would cover a ring on the element itself. */}
        <div className="pointer-events-none absolute inset-0 border-[var(--highlight)] group-focus-visible:border-2 [[data-quiet]>&]:hidden" />
      </div>
      <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">{announcement}</div>
      <ZoomControls onIn={() => zoomButton(ZOOM_STEP)} onOut={() => zoomButton(1 / ZOOM_STEP)} onHome={home} onFit={zoomFit} locked={settings.lockViewport} atNear={!canZoomIn} atFar={!canZoomOut} />
      {clickError && <div role="alert" className="pointer-events-none absolute inset-x-0 bottom-3 text-center text-sm italic text-accent">{clickError}</div>}
      {glError && <div className="absolute inset-x-0 bottom-3 text-center text-sm italic text-accent">Graphs need WebGL2, which this browser does not provide ({glError}).</div>}
    </div>
  );
}
