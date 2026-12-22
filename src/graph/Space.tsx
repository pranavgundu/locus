import { useEffect, useRef, useState } from "react";
import { cubeHalf, useScene } from "../engine/scene";
import { useGraph } from "../state/store";
import { DEFAULT_CAMERA, DEFAULT_PERSPECTIVE, type ExpressionRow, MAX_SPIN, fieldRowId, PROJECTOR_SCALE, type Camera3D, type GraphSettings } from "../state/model";
import { onThemeChange, rgb, themeVar } from "./colors";
import { fieldOfView, pixelRatio, project, Renderer3D, type Curve3, type Points3, type Probe, type Surface } from "./renderers/3d";
import { gridStep, gridValues, parseTickStep, tickLabel } from "./ticks";
import { ZoomControls } from "./Zoom";
import { registerCommand } from "../lib/shortcuts";
import { registerPlot } from "./exporter";
import { watchPixelRatio } from "./dpr";
import { replaceLost } from "./recover";
import { pointLabelLayout } from "./guides";
import { formatPointLabel } from "../lib/format";
import { runClick } from "../engine/actions";
import type { Pt3 } from "../lib/types";
import { invalidateGeometry, type RowGeometry, rowGeometry } from "./geometry";

const MIN_ZOOM = 0.02, MAX_ZOOM = 50;
const clampZoom = (z: number) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, z));
/** Tilt stops just short of straight down or up, where the camera's "up" would be undefined. */
const MAX_ELEVATION = Math.PI / 2 - 1e-3;
const clampElevation = (el: number) => Math.max(-MAX_ELEVATION, Math.min(MAX_ELEVATION, el));
/** Looking straight down the z-axis with x to the right and y up, as in Desmos 3D's XY view. */
const XY_VIEW = { azimuth: -Math.PI / 2, elevation: MAX_ELEVATION };
/** One arrow-key press turns the cube this far (radians); a held key speeds up to KEY_MAX times that. */
const KEY_STEP = Math.PI / 36, KEY_ACCEL = 1.15, KEY_MAX = 4;
/** A drag released faster than this (radians per millisecond) leaves the cube spinning. */
const SPIN_MIN = 2e-4;
/** Asked each time: the preference can change while the page is open. */
const stillness = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : null;
const prefersStill = () => !!stillness?.matches;
/** A press that moves less than this (CSS pixels) is a click. */
const CLICK_SLOP = 5;
/** How near a point the pointer must be to hit it, for a mouse and for a finger. */
const HIT_RADIUS = 12, TOUCH_RADIUS = 22;
/** A point with a label or an action on click. */
type Mark = { key: string; p: Pt3; text: string | null; row: ExpressionRow; click: string | null };
/** Axis names stand just past the faces of the cube, in half-widths. */
const NAME_AT = 1.1;
const axisPoint = (axis: number, k: number): Pt3 => ({ x: axis === 0 ? k : 0, y: axis === 1 ? k : 0, z: axis === 2 ? k : 0 });
const turnable = (s: GraphSettings) => !s.lockViewport && !s.noRotation;
const zoomable = (s: GraphSettings) => !s.lockViewport && !s.noZoom;

export function Plot3D() {
  const host = useRef<HTMLDivElement>(null);
  const glCanvas = useRef<HTMLCanvasElement>(null);
  const labelCanvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<Renderer3D | null>(null);
  const size = useRef({ width: 0, height: 0 });
  const [glError, setGlError] = useState<string | null>(null);
  /** Counts the canvases made: a lost WebGL context the browser does not restore needs a new one. */
  const [canvasKey, setCanvasKey] = useState(0);
  const locked = useGraph(s => s.settings.lockViewport);
  const noZoom = useGraph(s => !!s.settings.noZoom), noRotation = useGraph(s => !!s.settings.noRotation);
  const atNear = useGraph(s => s.camera.zoom >= MAX_ZOOM), atFar = useGraph(s => s.camera.zoom <= MIN_ZOOM);
  const result = useScene((s) => s.result);
  const complexPlane = result?.mode === "3d" && [...result.rows.values()].some(
    (row) => row.complex_function && !row.error && !result.doc.styles.get(row.id)?.hidden,
  );
  const complexPlaneActive = useRef(false);

  /** One reused camera object, mutated per paint; consumers use it synchronously and never keep it. */
  const camera = useRef({ azimuth: 0, elevation: 0, half: 1, width: 0, height: 0, dpr: 1, fov: 0, lit: true, rich: false, translucent: false, scale: 1 });
  const cam = () => {
    const c = useGraph.getState().camera;
    const s = useGraph.getState().settings;
    const out = camera.current;
    out.azimuth = c.azimuth; out.elevation = c.elevation; out.half = cubeHalf(c.zoom);
    out.width = size.current.width; out.height = size.current.height; out.dpr = pixelRatio();
    out.fov = fieldOfView(s.perspective ?? DEFAULT_PERSPECTIVE); out.lit = !s.noLighting; out.rich = !!s.richLighting; out.translucent = !!s.translucent; out.scale = s.projector ? PROJECTOR_SCALE : 1;
    return out;
  };

  const paint = () => {
    const r = renderer.current, c = cam();
    if (!r || !c.width || !c.height) return;
    r.draw(c, probes(c));
    labels(r, c);
  };
  const frame = useRef(0);
  const schedule = () => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => { frame.current = 0; paint(); });
  };
  /** Paint now, in the same frame as a layout change, so the canvas is never shown stretched. */
  const paintNow = () => {
    cancelAnimationFrame(frame.current);
    frame.current = 0;
    paint();
  };

  const tickStep = (half: number) => {
    const s = useGraph.getState().settings;
    const fixed = parseTickStep(s.xTickStep);
    const pixels = Math.min(size.current.width, size.current.height);
    if (fixed && pixels > 0 && fixed.step / (2 * half / pixels) >= 8) return { major: fixed.step, pi: fixed.pi };
    return gridStep(half / 3.2, s.gridSpacing / 90);
  };

  /** Points with a label or an action, from the rows on screen. */
  const marks = useRef<Mark[]>([]);
  const marksEpoch = useRef(0);
  const hovered = useRef<string | null>(null);
  const collectMarks = () => {
    const res = useScene.getState().result, found: Mark[] = [];
    if (res?.mode === "3d") for (const row of useGraph.getState().rows) {
      if (row.kind !== "expression" || row.hidden) continue;
      const label = row.label?.trim() ? row.label : null, click = row.click?.trim() && !row.hidePoints ? row.click : null;
      const g = res.rows.get(row.id)?.graph;
      if ((!label && !click) || !g || res.doc.styles.get(row.id)?.hidden !== false) continue;
      // `${expr}` labels come resolved from the engine, matched to drawn points by position.
      const resolved = label?.includes("${") ? [...res.rows.get(row.id)?.labels ?? []] : [];
      const points: Pt3[] = [...(g.points3d ?? []), ...g.points.map((p) => ({ x: p.x, y: p.y, z: 0 }))];
      points.forEach((p, i) => {
        const at = resolved.findIndex((l) => l.x === p.x && l.y === p.y && (l.z ?? 0) === p.z);
        const template = at >= 0 ? resolved.splice(at, 1)[0].text : label;
        found.push({ key: `${row.id}#${i}`, p, row, click, text: template === null ? null : formatPointLabel(template, p, i) });
      });
    }
    if (!found.length && !marks.current.length) return;
    marks.current = found;
    marksEpoch.current++;
  };
  const inBox = (p: Pt3, half: number) => Math.max(Math.abs(p.x), Math.abs(p.y), Math.abs(p.z)) <= half * 1.0001;

  /** The numbers along each axis, in world units. */
  const tickValues = (h: number) => {
    const s = useGraph.getState().settings, step = tickStep(h).major;
    return s.axisNumbers && !s.noAxes3d ? gridValues(-h, h, step).filter((v) => Math.abs(v) > step * 1e-9) : [];
  };
  /** Text belongs to a place in the box: where a surface hides that place, the text goes too. */
  const probes = (c: ReturnType<typeof cam>): Probe[] => {
    const out: Probe[] = [];
    for (const axis of [0, 1, 2]) {
      out.push({ key: `name ${axis}`, p: axisPoint(axis, c.half * NAME_AT) });
      for (const v of tickValues(c.half)) out.push({ key: `${axis} ${v}`, p: axisPoint(axis, v) });
    }
    for (const m of marks.current) if (inBox(m.p, c.half)) out.push(m);
    return out;
  };

  /** What the label canvas was last drawn for; it is repainted only when this changes. */
  const labelsDrawn = useRef("");
  const themeEpoch = useRef(0);
  /** Axis names and numbers and point labels, drawn flat over the GL canvas (the tick marks are GL geometry). */
  const labels = (r: Renderer3D, c: ReturnType<typeof cam>) => {
    const cv = labelCanvas.current!, ctx = cv.getContext("2d")!;
    const st = useGraph.getState().settings;
    const signature = [c.azimuth, c.elevation, c.half, c.width, c.height, c.dpr, c.fov, st.projector, st.axisNumbers, st.noAxes3d, st.noAxisNames,
      st.grid, st.gridSpacing, st.xTickStep, complexPlaneActive.current, themeEpoch.current, r.seenVersion, marksEpoch.current, hovered.current, typeof document === "undefined" ? "" : document.fonts?.status].join("|");
    const pw = Math.round(c.width * c.dpr), ph = Math.round(c.height * c.dpr);
    if (signature === labelsDrawn.current && cv.width === pw && cv.height === ph) return;
    labelsDrawn.current = signature;
    if (cv.width !== pw || cv.height !== ph) { cv.width = pw; cv.height = ph; }
    ctx.setTransform(c.dpr, 0, 0, c.dpr, 0, 0);
    ctx.clearRect(0, 0, c.width, c.height);
    const m = r.matrix(c), h = c.half;
    const settings = useGraph.getState().settings, scale = settings.projector ? PROJECTOR_SCALE : 1;
    const css = { getPropertyValue: themeVar };
    const paper = css.getPropertyValue("--graph"), text = css.getPropertyValue("--text");
    const at = (v: number[]) => project(m, { x: v[0], y: v[1], z: v[2] }, h, c.width, c.height);
    // Text sits on a halo of paper so it reads over surfaces and grid lines.
    ctx.lineJoin = "round";
    // On a plain screen its hairlines would drown in that halo, so the letters are drawn a touch bolder there.
    const bold = c.dpr < 1.5 ? 0.5 : 0;
    const inked = (s: string, x: number, y: number, halo: number) => {
      if (halo) { ctx.strokeStyle = paper; ctx.lineWidth = halo; ctx.strokeText(s, x, y); }
      if (bold) { ctx.strokeStyle = text; ctx.lineWidth = bold; ctx.strokeText(s, x, y); }
      ctx.fillText(s, x, y);
    };
    const write = (s: string, x: number, y: number) => inked(s, x, y, 3 * scale);
    // Point labels, placed and styled as in 2D. They go first: a number on an axis gives way to them.
    const placed: { x0: number; x1: number; y0: number; y1: number }[] = [];
    ctx.textAlign = "left";
    ctx.textBaseline = "middle";
    ctx.fillStyle = text;
    for (const mark of marks.current) {
      if (!mark.text || !inBox(mark.p, h) || !r.sees(mark.key) || (mark.row.labelOnHover && hovered.current !== mark.key)) continue;
      const p = project(m, mark.p, h, c.width, c.height);
      if (p.w <= 0) continue;
      ctx.font = `${15 * (mark.row.labelSize ?? 1)}px 'Latin Modern', serif`;
      const wide = ctx.measureText(mark.text).width;
      const { size, x, y, dx, dy, angle } = pointLabelLayout(mark.row, { x: p.x, y: p.y, width: c.width, height: c.height, text: wide });
      placed.push({ x0: p.x - 6, x1: p.x + 6, y0: p.y - 6, y1: p.y + 6 });
      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.rotate(angle);
      const left = x * wide + dx, middle = (y + 0.5) * 1.2 * size + dy;
      inked(mark.text, left, middle, mark.row.labelNoOutline ? 0 : 4);
      if (!angle) placed.push({ x0: p.x + left, x1: p.x + left + wide, y0: p.y + middle - size / 2, y1: p.y + middle + size / 2 });
      ctx.restore();
    }
    ctx.textAlign = "center";
    const g3 = tickStep(h), step = g3.major;
    const values = tickValues(h);
    const names = !settings.noAxes3d && !settings.noAxisNames;
    const axisNames = complexPlaneActive.current ? ["Re", "Im", "z"] : ["x", "y", "z"];
    for (const axis of [0, 1, 2]) {
      const unit = (k: number) => [0, 1, 2].map((i) => (i === axis ? k : 0));
      const from = at(unit(-h)), to = at(unit(h));
      // A straight axis projects to a straight line: one direction serves every tick.
      const dx = to.x - from.x, dy = to.y - from.y, length = Math.hypot(dx, dy);
      const name = at(unit(h * NAME_AT));
      // An axis pointing at the viewer ends on the crossing of the other two: its name stands beside it.
      if (length < 24 * scale) { name.x += 14 * scale; name.y -= 14 * scale; }
      ctx.font = `italic ${17 * scale}px 'Latin Modern'`;
      ctx.fillStyle = text;
      if (names && name.w > 0 && r.sees(`name ${axis}`)) {
        const label = axisNames[axis];
        const halfWidth = ctx.measureText(label).width / 2 + 4 * scale;
        write(label, name.x, name.y);
        placed.push({ x0: name.x - halfWidth, x1: name.x + halfWidth, y0: name.y - 10 * scale, y1: name.y + 10 * scale });
      }
      // An axis seen nearly end-on has no room for numbers.
      if (!values.length || length < 60 * scale) continue;
      const tx = dx / length, ty = dy / length;
      // Numbers go below the axis, or to its left when it is upright.
      let nx = -ty, ny = tx;
      if (Math.abs(ty) > 0.9 ? nx > 0 : ny < 0) { nx = -nx; ny = -ny; }
      ctx.font = `${12 * scale}px 'Latin Modern'`;
      const widest = Math.max(...values.map((v) => ctx.measureText(tickLabel(v, step, g3.pi)).width));
      // Room each number needs along the axis, against the room one step gets on screen.
      const need = Math.abs(tx) * (widest + 8 * scale) + Math.abs(ty) * (16 * scale);
      const every = Math.max(1, Math.ceil(need / (length * step / (2 * h))));
      const gap = 9 * scale + (Math.abs(nx) * widest) / 2 + Math.abs(ny) * 7 * scale;
      for (const v of values) {
        if (Math.round(v / step) % every) continue;
        const p = at(unit(v));
        if (p.w <= 0 || !r.sees(`${axis} ${v}`)) continue;
        const label = tickLabel(v, step, g3.pi), x = p.x + nx * gap, y = p.y + ny * gap;
        // Where two axes line up on screen, the first number placed keeps the spot.
        const box = { x0: x - ctx.measureText(label).width / 2 - 2, x1: x + ctx.measureText(label).width / 2 + 2, y0: y - 7 * scale, y1: y + 7 * scale };
        if (placed.some((b) => b.x0 < box.x1 && box.x0 < b.x1 && b.y0 < box.y1 && box.y0 < b.y1)) continue;
        placed.push(box);
        write(label, x, y);
      }
    }
  };

  const theme = (r: Renderer3D) => {
    themeEpoch.current++;
    invalidateGeometry();
    r.paper = rgb("--graph");
    r.rule = rgb("--rule");
    r.axis = rgb("--axis");
    r.grid = rgb("--grid");
  };

  const setGuides = () => {
    const h = cubeHalf(useGraph.getState().camera.zoom), s = useGraph.getState().settings, step = tickStep(h).major;
    const axes = !s.noAxes3d;
    renderer.current?.setGuides(h, step, axes && s.grid, tickValues(h), axes, complexPlaneActive.current);
  };
  const guides = () => { setGuides(); schedule(); };

  // While a row is being typed, a half-finished expression (`z=x+`) is an error for a moment.
  const held = useRef(new Map<string, RowGeometry>());
  /** Rows currently drawn from held geometry; only they depend on which row has focus. */
  const holding = useRef(0);
  const rebuild = () => {
    const r = renderer.current, res = useScene.getState().result;
    collectMarks();
    if (!r) return;
    guides();
    if (res?.mode !== "3d") return schedule();
    const active = useGraph.getState().active, editing = active ? fieldRowId(active) : null;
    const surfaces: Surface[] = [], curves: Curve3[] = [], points: Points3[] = [];
    const keep = new Map<string, RowGeometry>();
    holding.current = 0;
    for (const [id, row] of res.rows) {
      let geometry = rowGeometry(id, res);
      if (geometry && !row.error) keep.set(id, geometry);
      else if (row.error && id === editing && held.current.has(id)) { keep.set(id, (geometry = held.current.get(id)!)); holding.current++; }
      if (!geometry) continue;
      surfaces.push(...geometry.surfaces);
      curves.push(...geometry.curves);
      points.push(...geometry.points);
    }
    held.current = keep;
    r.setScene(surfaces, curves, points, Math.max(Math.abs(res.bounds.x_min), Math.abs(res.bounds.x_max)));
    schedule();
  };

  useEffect(() => {
    const canvas = glCanvas.current!;
    const setup = () => {
      try {
        renderer.current = new Renderer3D(canvas);
        renderer.current.onSettle = () => schedule();
        // Text that appears or goes needs only the text redrawn, unless the view has moved on.
        renderer.current.onSeen = (stale) => { if (stale) schedule(); else if (renderer.current) labels(renderer.current, cam()); };
        theme(renderer.current);
        setGlError(null);
      } catch (error) {
        setGlError(error instanceof Error ? error.message : String(error));
      }
    };
    const restored = () => { setup(); rebuild(); };
    const lost = (event: Event) => {
      event.preventDefault();
      renderer.current?.dispose();
      renderer.current = null;
    };
    canvas.addEventListener("webglcontextlost", lost);
    canvas.addEventListener("webglcontextrestored", restored);
    const stopWatching = replaceLost(canvas, () => setCanvasKey((n) => n + 1));
    setup();
    // A replacement canvas starts empty: nothing else will ask for the scene again.
    if (canvasKey) rebuild();
    const ro = new ResizeObserver(([e]) => {
      size.current = { width: e.contentRect.width, height: e.contentRect.height };
      useGraph.getState().setGraphSize(e.contentRect.width, e.contentRect.height);
      // Tick spacing depends on the pane size; the picture must match the new size this frame.
      setGuides();
      paintNow();
    });
    ro.observe(host.current!);
    const stopDpr = watchPixelRatio(schedule);
    const off = onThemeChange(() => { if (renderer.current) { theme(renderer.current); rebuild(); } });
    const unregister = registerPlot({ canvases: () => [glCanvas.current!, labelCanvas.current!], built: () => null, transform: () => ({ cx: 0, cy: 0, sx: 1, sy: 1, ...size.current, dpr: pixelRatio() }), paint, rest: (on) => { if (renderer.current) renderer.current.forceRest = on; } });
    return () => {
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", restored);
      stopWatching(); ro.disconnect(); stopDpr(); off(); unregister(); cancelAnimationFrame(frame.current); frame.current = 0; renderer.current?.dispose(); renderer.current = null; };
  }, [canvasKey]);

  useEffect(() => {
    complexPlaneActive.current = complexPlane;
    rebuild();
  }, [result, complexPlane]);
  // Camera-only changes do not need a React render or geometry upload.
  useEffect(() => useGraph.subscribe((s, previous) => {
    // Leaving a row that shows its last good graph drops it; other focus moves change nothing drawn.
    if (s.active !== previous.active && holding.current) rebuild();
    // Labels and actions are the row's own; changing them recalculates nothing.
    if (s.rows !== previous.rows) { const epoch = marksEpoch.current; collectMarks(); if (epoch !== marksEpoch.current) schedule(); }
    const a = s.settings, b = previous.settings;
    if (a.grid !== b.grid || a.gridSpacing !== b.gridSpacing || a.xTickStep !== b.xTickStep || a.axisNumbers !== b.axisNumbers
      || a.noAxes3d !== b.noAxes3d) return guides();
    if (a.projector !== b.projector || a.perspective !== b.perspective || a.translucent !== b.translucent
      || a.noLighting !== b.noLighting || a.richLighting !== b.richLighting || a.noAxisNames !== b.noAxisNames) schedule();
    if ((a.noRotation && !b.noRotation) || (a.lockViewport && !b.lockViewport)) stopSpin();
    if (s.camera === previous.camera) return;
    if (s.camera.zoom !== previous.camera.zoom) guides();
    else schedule();
  }), []);

  // Drag orbits; two fingers pinch; wheel and the buttons change the cube's range, which re-samples.
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<{ distance: number; zoom: number } | null>(null);
  const drag = useRef<{ x: number; y: number; az: number; el: number } | null>(null);
  /** The latest drag movement, for the spin a fast release leaves behind (radians per ms). */
  const motion = useRef<{ t: number; az: number; velocity: number } | null>(null);
  const spinFrame = useRef(0), animation = useRef(0);
  const stopFrames = () => { cancelAnimationFrame(spinFrame.current); spinFrame.current = 0; cancelAnimationFrame(animation.current); animation.current = 0; };
  /** Stops any turn, and forgets the saved spin so the graph reopens still. */
  const stopSpin = () => {
    stopFrames();
    const s = useGraph.getState();
    if (s.camera.spin !== undefined) { const { spin: _, ...camera } = s.camera; s.setCamera(camera); }
  };
  /** Turn at the camera's saved spin until it is cleared or rotation is switched off; the loop
   *  reads the store each frame, so loading a graph or stopping the spin ends it. */
  const runSpin = () => {
    if (spinFrame.current || prefersStill()) return;
    let last = performance.now();
    const step = (now: number) => {
      const s = useGraph.getState(), v = s.camera.spin;
      if (!v || !turnable(s.settings) || prefersStill()) { spinFrame.current = 0; return; }
      s.setCamera({ ...s.camera, azimuth: s.camera.azimuth + Math.max(-MAX_SPIN, Math.min(MAX_SPIN, v)) * (now - last) });
      last = now;
      spinFrame.current = requestAnimationFrame(step);
    };
    spinFrame.current = requestAnimationFrame(step);
  };
  /** Keep turning at `velocity` until something stops it, as a released drag does in Desmos 3D. */
  const spin = (velocity: number) => {
    stopFrames();
    const s = useGraph.getState();
    s.setCamera({ ...s.camera, spin: velocity });
    runSpin();
  };
  /** Turn smoothly to an orientation, along the shorter way round. */
  const orient = (target: Pick<Camera3D, "azimuth" | "elevation">) => {
    stopSpin();
    const from = useGraph.getState().camera, start = performance.now(), ms = prefersStill() ? 0 : 450;
    const turn = Math.atan2(Math.sin(target.azimuth - from.azimuth), Math.cos(target.azimuth - from.azimuth));
    const step = (now: number) => {
      const u = ms ? Math.min(1, (now - start) / ms) : 1, ease = u * u * (3 - 2 * u), s = useGraph.getState();
      s.setCamera({ ...s.camera, azimuth: from.azimuth + turn * ease, elevation: from.elevation + (target.elevation - from.elevation) * ease });
      animation.current = u < 1 ? requestAnimationFrame(step) : 0;
    };
    animation.current = requestAnimationFrame(step);
  };
  useEffect(() => {
    // A graph saved or loaded with a spin keeps turning.
    const start = () => { const s = useGraph.getState(); if (s.camera.spin && turnable(s.settings)) runSpin(); };
    start();
    const off = useGraph.subscribe((s, previous) => { if (s.camera.spin && !previous.camera.spin) start(); });
    return () => { off(); stopFrames(); };
  }, []);
  /** Where the pointer went down, while it may still turn out to be a click. */
  const press = useRef<{ id: number; x: number; y: number } | null>(null);
  const [clickError, setClickError] = useState<string | null>(null);
  useEffect(() => { if (clickError) { const t = window.setTimeout(() => setClickError(null), 4000); return () => clearTimeout(t); } }, [clickError]);
  /** The nearest visible labelled or clickable point under the pointer. */
  const markAt = (e: React.PointerEvent): Mark | null => {
    const r = renderer.current, c = cam();
    if (!r || !marks.current.length || !c.width) return null;
    const box = host.current!.getBoundingClientRect(), m = r.matrix(c);
    let best: Mark | null = null, distance = e.pointerType === "touch" ? TOUCH_RADIUS : HIT_RADIUS;
    for (const mark of marks.current) {
      if (!inBox(mark.p, c.half) || !r.sees(mark.key)) continue;
      const p = project(m, mark.p, c.half, c.width, c.height), d = Math.hypot(p.x - (e.clientX - box.left), p.y - (e.clientY - box.top));
      if (p.w > 0 && d < distance) { best = mark; distance = d; }
    }
    return best;
  };
  const hover = (mark: Mark | null) => {
    host.current!.style.cursor = mark?.click ? "pointer" : "";
    if (hovered.current === (mark?.key ?? null)) return;
    hovered.current = mark?.key ?? null;
    schedule();
  };
  const onDown = (e: React.PointerEvent) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    // A click anywhere stops a spin, and only that: its aim was at a moving picture.
    press.current = pointers.current.size || spinFrame.current ? null : { id: e.pointerId, x: e.clientX, y: e.clientY };
    stopSpin();
    // A third touch would move the two-finger gesture, or the drag left after one finger lifts.
    if (useGraph.getState().settings.lockViewport || pointers.current.size >= 2) return;
    host.current!.setPointerCapture(e.pointerId);
    renderer.current?.setInteracting(true);
    motion.current = null;
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const c = useGraph.getState().camera;
    if (pointers.current.size === 2) {
      const [a, b] = [...pointers.current.values()];
      pinch.current = { distance: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)), zoom: c.zoom };
      drag.current = null;
    } else if (pointers.current.size === 1) drag.current = { x: e.clientX, y: e.clientY, az: c.azimuth, el: c.elevation };
  };
  const onMove = (e: React.PointerEvent) => {
    if (!e.buttons) hover(markAt(e));
    if (press.current && Math.hypot(e.clientX - press.current.x, e.clientY - press.current.y) >= CLICK_SLOP) press.current = null;
    if (useGraph.getState().settings.lockViewport) return;
    if (!pointers.current.has(e.pointerId)) return;
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const s = useGraph.getState();
    if (pinch.current) {
      const [a, b] = [...pointers.current.values()];
      if (!a || !b || !zoomable(s.settings)) return;
      s.setCamera({ ...s.camera, zoom: clampZoom(pinch.current.zoom * Math.hypot(a.x - b.x, a.y - b.y) / pinch.current.distance) });
      return;
    }
    const d = drag.current;
    if (!d || !turnable(s.settings)) return;
    // A full drag across the shorter side of the pane turns the cube about 200°,
    // whatever the pane's size.
    const rate = 3.5 / Math.max(200, Math.min(size.current.width, size.current.height));
    const azimuth = d.az - (e.clientX - d.x) * rate, now = performance.now(), m = motion.current;
    // Smooth the velocity a little so one jittery event does not decide the spin.
    const velocity = m && now > m.t ? (azimuth - m.az) / (now - m.t) : 0;
    motion.current = { t: now, az: azimuth, velocity: m ? 0.5 * m.velocity + 0.5 * velocity : velocity };
    s.setCamera({ ...s.camera, azimuth, elevation: clampElevation(d.el + (e.clientY - d.y) * rate) });
  };
  const onUp = (e: React.PointerEvent) => {
    const pressed = press.current;
    if (pressed?.id === e.pointerId) {
      press.current = null;
      const mark = e.type === "pointerup" ? markAt(e) : null;
      if (mark?.click) { setClickError(null); runClick(mark.click).catch((err) => setClickError(err instanceof Error ? err.message : String(err))); }
    }
    if (!pointers.current.delete(e.pointerId)) return;
    if (!pointers.current.size) renderer.current?.setInteracting(false);
    const wasPinch = !!pinch.current;
    pinch.current = null;
    const [p] = [...pointers.current.values()], c = useGraph.getState().camera;
    drag.current = p ? { x: p.x, y: p.y, az: c.azimuth, el: c.elevation } : null;
    // Let go while still moving and the cube keeps turning, as in Desmos 3D.
    const m = motion.current;
    motion.current = null;
    if (!p && !wasPinch && e.type === "pointerup" && m && performance.now() - m.t < 80 && Math.abs(m.velocity) > SPIN_MIN
      && turnable(useGraph.getState().settings) && !prefersStill()) spin(m.velocity);
  };
  const zoom = (f: number) => {
    const s = useGraph.getState();
    if (!zoomable(s.settings)) return;
    s.setCamera({ ...s.camera, zoom: clampZoom(s.camera.zoom * f) });
  };
  /** Arrow keys turn and tilt the focused cube; holding one speeds it up. Any other key stops a spin. */
  const keyRate = useRef(1);
  const onKey = (e: React.KeyboardEvent) => {
    const s = useGraph.getState();
    const turns: Record<string, [number, number]> = { ArrowLeft: [1, 0], ArrowRight: [-1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };
    const turn = turns[e.key];
    if (!turn) {
      stopSpin();
      // Alt+ and Alt− also work everywhere through the app-wide shortcuts; bare + and − here.
      if (!e.ctrlKey && !e.metaKey && (e.key === "=" || e.key === "+" || e.key === "-")) { e.preventDefault(); zoom(e.key === "-" ? 1 / 1.3 : 1.3); }
      return;
    }
    e.preventDefault();
    stopSpin();
    if (!turnable(s.settings)) return;
    keyRate.current = e.repeat ? Math.min(KEY_MAX, keyRate.current * KEY_ACCEL) : 1;
    const step = KEY_STEP * keyRate.current * (e.shiftKey ? 3 : 1);
    s.setCamera({ ...s.camera, azimuth: s.camera.azimuth + turn[0] * step, elevation: clampElevation(s.camera.elevation + turn[1] * step) });
  };
  const home = () => {
    const { settings, camera } = useGraph.getState();
    if (settings.lockViewport) return;
    stopSpin();
    // Reset only what may be moved.
    useGraph.getState().setCamera({ ...DEFAULT_CAMERA, ...(settings.noZoom && { zoom: camera.zoom }),
      ...(settings.noRotation && { azimuth: camera.azimuth, elevation: camera.elevation }) });
  };
  const keys = useRef({ zoom, home });
  keys.current = { zoom, home };
  useEffect(() => {
    const off = [
      registerCommand("zoom-in", () => keys.current.zoom(1.3)),
      registerCommand("zoom-out", () => keys.current.zoom(1 / 1.3)),
      registerCommand("zoom-home", () => keys.current.home()),
      registerCommand("focus-graph", () => host.current?.focus()),
    ];
    return () => off.forEach((f) => f());
  }, []);
  useEffect(() => {
    const el = host.current!;
    let pending = 1, wheelFrame = 0;
    // Apply at most once per frame; scene sync schedules the resample.
    const apply = () => {
      if (!wheelFrame) wheelFrame = requestAnimationFrame(() => {
        wheelFrame = 0; zoom(pending); pending = 1;
      });
    };
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      if (!zoomable(useGraph.getState().settings)) return;
      // Safari may report one trackpad pinch both ways.
      if (e.ctrlKey && (pinched !== null || performance.now() - lastPinch < 100)) return;
      const dy = e.deltaMode === 1 ? e.deltaY * 30 : e.deltaMode === 2 ? e.deltaY * el.clientHeight : e.deltaY;
      // Trackpad pinches arrive as ctrl+wheel with small deltas; they get a higher gain.
      // Hold low-cost frames while wheel events keep arriving; the renderer settles ~150 ms after the last.
      renderer.current?.setInteracting(true);
      renderer.current?.setInteracting(false);
      pending *= Math.exp(-Math.max(-300, Math.min(300, dy)) * (e.ctrlKey ? 0.01 : 0.002));
      apply();
    };
    // Safari reports a trackpad pinch as gesture events with a running scale. A pinch on a touchscreen
    // raises them too, but there the two pointers already zoom.
    let pinched: number | null = null, lastPinch = -Infinity;
    const gesture = (event: Event) => {
      event.preventDefault();
      if (event.type === "gestureend") { if (pinched !== null) renderer.current?.setInteracting(false); pinched = null; return; }
      lastPinch = performance.now();
      const scale = (event as Event & { scale: number }).scale;
      if (pointers.current.size || !(scale > 0) || !zoomable(useGraph.getState().settings)) return;
      if (event.type === "gesturestart" || pinched === null) { pinched = scale; renderer.current?.setInteracting(true); return; }
      pending *= scale / pinched;
      pinched = scale;
      apply();
    };
    el.addEventListener("wheel", wheel, { passive: false });
    const gestures = ["gesturestart", "gesturechange", "gestureend"];
    for (const type of gestures) el.addEventListener(type, gesture, { passive: false });
    return () => {
      el.removeEventListener("wheel", wheel);
      for (const type of gestures) el.removeEventListener(type, gesture);
      cancelAnimationFrame(wheelFrame);
    };
  }, []);

  return (
    <div className="relative h-full w-full overflow-hidden bg-graph">
      <div ref={host} tabIndex={0} role="application" aria-label={complexPlane
        ? "3D graph. The real and imaginary axes form the complex plane at height zero. Arrow keys turn the cube."
        : "3D graph. Arrow keys turn the cube; plus and minus zoom."}
        className={`group absolute inset-0 touch-none outline-none ${locked || noRotation ? "" : "cursor-grab active:cursor-grabbing"}`} onPointerLeave={() => hover(null)} onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp} onLostPointerCapture={onUp} onKeyDown={onKey}>
        <canvas key={canvasKey} ref={glCanvas} className="absolute inset-0 h-full w-full" />
        <canvas ref={labelCanvas} className="pointer-events-none absolute inset-0 h-full w-full" />
        {/* Over the canvases, which would cover a ring on the element itself. */}
        <div className="pointer-events-none absolute inset-0 ring-inset ring-[var(--highlight)] group-focus-visible:ring-2" />
      </div>
      <ZoomControls onIn={() => zoom(1.3)} onOut={() => zoom(1 / 1.3)} onHome={home} locked={locked || noZoom} atNear={atNear} atFar={atFar} homeLocked={locked || (noZoom && noRotation)}>
        <OrientButton title="Default orientation" disabled={locked || noRotation} onClick={() => orient(DEFAULT_CAMERA)}>
          <path d="M12 3 4 7.5v9L12 21l8-4.5v-9z" /><path d="M4 7.5 12 12l8-4.5M12 12v9" />
        </OrientButton>
        <OrientButton title="Look down the z-axis (xy view)" disabled={locked || noRotation} onClick={() => orient(XY_VIEW)}>
          <rect x="4.5" y="4.5" width="15" height="15" rx="1" /><path d="M12 4.5v15M4.5 12h15" />
        </OrientButton>
      </ZoomControls>
      {clickError && <div role="alert" className="pointer-events-none absolute inset-x-0 bottom-3 text-center text-sm italic text-accent">{clickError}</div>}
      {glError && <div className="absolute inset-x-0 bottom-3 text-center text-sm italic text-accent">3D graphs need WebGL2 ({glError}).</div>}
    </div>
  );
}

function OrientButton({ title, disabled, onClick, children }: { title: string; disabled?: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <button className="grid h-8 w-8 place-items-center rounded-md text-muted hover:bg-hover hover:text-text disabled:opacity-35 disabled:hover:bg-transparent"
      title={title} aria-label={title} disabled={disabled} onClick={onClick}>
      <svg viewBox="0 0 24 24" className="h-[18px] w-[18px] fill-none stroke-current" strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round">{children}</svg>
    </button>
  );
}
