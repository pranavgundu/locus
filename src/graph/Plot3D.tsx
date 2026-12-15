import { useEffect, useRef, useState } from "react";
import { RowMemo } from "./row-memo";
import { cubeHalf, useScene } from "../engine/scene";
import { useGraph } from "../state/store";
import { DEFAULT_CAMERA, DEFAULT_INEQUALITY_FILL, DEFAULT_PERSPECTIVE, fieldRowId, PROJECTOR_SCALE, type Camera3D, type GraphSettings } from "../state/model";
import { onThemeChange, rgb, themeVar } from "./colors";
import { fieldOfView, pixelRatio, project, Renderer3D, type Curve3, type Points3, type Surface } from "./renderers/3d";
import { gridStep, gridValues, parseTickStep, tickLabel } from "./ticks";
import { ZoomControls } from "./Plot2D";
import { registerCommand } from "../lib/shortcuts";
import { registerPlot } from "./exporter";
import { watchPixelRatio } from "./dpr";
import { surfaceContours } from "./contours3d";
import type { SceneResult } from "../engine/scene";
import type { SurfaceMesh } from "../engine/surface-mesh";
import type { GraphOutput, Triangle, VertexColor } from "../lib/types";

type RowGeometry = { surfaces: Surface[]; curves: Curve3[]; points: Points3[] };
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
const turnable = (s: GraphSettings) => !s.lockViewport && !s.noRotation;
const zoomable = (s: GraphSettings) => !s.lockViewport && !s.noZoom;

/** 2D triangles laid on the plane z = 0, facing up. `colors` holds one color per triangle
 *  from a color field; a negative red channel leaves that triangle the row's color. */
function floorMesh(tris: Triangle[], colors?: VertexColor[]): SurfaceMesh {
  const positions = new Float32Array(tris.length * 9), normals = new Float32Array(tris.length * 9);
  const painted = colors?.length ? new Float32Array(tris.length * 9).fill(-1) : null;
  tris.forEach((t, i) => t.forEach((p, j) => {
    const k = i * 9 + j * 3;
    positions[k] = p.x; positions[k + 1] = p.y;
    normals[k + 2] = 1;
    const c = colors?.[i];
    if (painted && c && c[0] >= 0) painted.set(c, k);
  }));
  return { positions, normals, colors: painted };
}

/** One row's drawable geometry, in world units. */
/** Contour lines depend only on the mesh and the level count; keep them while the mesh lives. */
const contourCache = new WeakMap<object, Map<string, ReturnType<typeof surfaceContours>>>();
function contoursOf(mesh: object & Parameters<typeof surfaceContours>[0], count: number, axis?: "x" | "y") {
  let byKey = contourCache.get(mesh);
  if (!byKey) contourCache.set(mesh, (byKey = new Map()));
  const key = `${axis ?? "z"}:${count}`;
  let lines = byKey.get(key);
  if (!lines) byKey.set(key, (lines = surfaceContours(mesh, count, axis)));
  return lines;
}

/** Geometry per row, reused while the row's GraphOutput and style are unchanged (the scene cache hands back identical objects for unchanged rows). */
const geometryMemo = new RowMemo<RowGeometry | null>();
function rowGeometry(id: string, result: SceneResult): RowGeometry | null {
  const g = result.rows.get(id)?.graph, style = result.doc.styles.get(id);
  if (!style || style.hidden || !g) return null;
  return geometryMemo.get(g, style, () => buildRowGeometry(id, g, style));
}
function buildRowGeometry(id: string, g: GraphOutput, style: NonNullable<ReturnType<SceneResult["doc"]["styles"]["get"]>>): RowGeometry | null {
  const surfaces: Surface[] = [], curves: Curve3[] = [], points: Points3[] = [];
  const color = (g.color ?? rgb(style.color)) as ReturnType<typeof rgb>;
  const mesh = g.surface_mesh;
  // Opaque: translucent faces drawn in mesh order show back faces through the depth test as stripes.
  if (mesh) surfaces.push({ id, mesh, color, alpha: 1 });
  // Darkened ink so the lines read against the lit surface.
  const ink = color.map((v) => v * 0.45) as typeof color;
  if (mesh && style.contours) {
    const lines = contoursOf(mesh, style.contours);
    if (lines.length) curves.push({ id: `${id}#contours`, paths: lines, color: ink, alpha: 1, width: 1.5 });
  }
  if (mesh && style.verticalContours) {
    const lines = [...contoursOf(mesh, style.verticalContours, "x"), ...contoursOf(mesh, style.verticalContours, "y")];
    if (lines.length) curves.push({ id: `${id}#vertical`, paths: lines, color: ink, alpha: 1, width: 1.5 });
  }
  const paths = [...(g.space_segments ?? []), ...(g.connected_paths3d ?? []).map((p) => p.points)];
  if (paths.length && !style.hideLines) curves.push({ id, paths, color, alpha: style.opacity, width: style.lineWidth });
  // Plain 2D curves (y = f(x)) lie on the floor plane z = 0, and so does the shading of a
  // 2D inequality, at the opacity it has in 2D.
  const flat = [...g.segments, ...g.contours].map((p) => p.map((q) => ({ x: q.x, y: q.y, z: 0, c: q.c })));
  if (flat.length && !mesh) curves.push({ id, paths: flat, color, alpha: style.opacity, width: style.lineWidth });
  if (g.inequality_mesh.length && !mesh) surfaces.push({
    id: `${id}#fill`, mesh: floorMesh(g.inequality_mesh, g.inequality_mesh_colors), color, alpha: style.fillOpacity ?? DEFAULT_INEQUALITY_FILL, flat: true,
  });
  const pts = [...(g.points3d ?? []), ...g.points.map((p) => ({ x: p.x, y: p.y, z: 0, c: p.c }))];
  // "Join points with lines" connects a point list in order, breaking at undefined points.
  if (style.connectPoints && pts.length > 1) {
    const runs: typeof pts[] = [[]];
    for (const p of pts) {
      if (Number.isFinite(p.x) && Number.isFinite(p.y) && Number.isFinite(p.z)) runs[runs.length - 1].push(p);
      else if (runs[runs.length - 1].length) runs.push([]);
    }
    const joined = runs.filter((r) => r.length > 1);
    if (joined.length) curves.push({ id: `${id}#joined`, paths: joined, color, alpha: style.opacity, width: style.lineWidth });
  }
  if (pts.length && !style.hidePoints) points.push({
    id, points: pts, color, alpha: style.opacity, shape: style.pointStyle, outline: style.pointOutline, size: style.pointSize ?? 5,
  });
  return surfaces.length || curves.length || points.length ? { surfaces, curves, points } : null;
}

export function Plot3D() {
  const host = useRef<HTMLDivElement>(null);
  const glCanvas = useRef<HTMLCanvasElement>(null);
  const labelCanvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<Renderer3D | null>(null);
  const size = useRef({ width: 0, height: 0 });
  const [glError, setGlError] = useState<string | null>(null);
  const locked = useGraph(s => s.settings.lockViewport);
  const noZoom = useGraph(s => !!s.settings.noZoom), noRotation = useGraph(s => !!s.settings.noRotation);
  const result = useScene((s) => s.result);
  const complexPlane = result?.mode === "3d" && [...result.rows.values()].some(
    (row) => row.complex_function && !row.error && !result.doc.styles.get(row.id)?.hidden,
  );
  const complexPlaneActive = useRef(false);

  /** One reused camera object, mutated per paint; consumers use it synchronously and never keep it. */
  const camera = useRef({ azimuth: 0, elevation: 0, half: 1, width: 0, height: 0, dpr: 1, fov: 0, lit: true, translucent: false });
  const cam = () => {
    const c = useGraph.getState().camera;
    const s = useGraph.getState().settings;
    const out = camera.current;
    out.azimuth = c.azimuth; out.elevation = c.elevation; out.half = cubeHalf(c.zoom);
    out.width = size.current.width; out.height = size.current.height; out.dpr = pixelRatio();
    out.fov = fieldOfView(s.perspective ?? DEFAULT_PERSPECTIVE); out.lit = !s.noLighting; out.translucent = !!s.translucent;
    return out;
  };

  const paint = () => {
    const r = renderer.current, c = cam();
    if (!r || !c.width || !c.height) return;
    r.draw(c);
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

  /** Axis names and numbers, drawn flat over the GL canvas (the tick marks are GL geometry). */
  /** What the label canvas was last drawn for; it is repainted only when this changes. */
  const labelsDrawn = useRef("");
  const themeEpoch = useRef(0);
  const labels = (r: Renderer3D, c: ReturnType<typeof cam>) => {
    const cv = labelCanvas.current!, ctx = cv.getContext("2d")!;
    const st = useGraph.getState().settings;
    const signature = [c.azimuth, c.elevation, c.half, c.width, c.height, c.dpr, c.fov, st.projector, st.axisNumbers, st.noAxes3d, st.noAxisNames,
      st.grid, st.gridSpacing, st.xTickStep, complexPlaneActive.current, themeEpoch.current, typeof document === "undefined" ? "" : document.fonts?.status].join("|");
    const pw = Math.round(c.width * c.dpr), ph = Math.round(c.height * c.dpr);
    if (signature === labelsDrawn.current && cv.width === pw && cv.height === ph) return;
    labelsDrawn.current = signature;
    if (cv.width !== pw || cv.height !== ph) { cv.width = pw; cv.height = ph; }
    ctx.setTransform(c.dpr, 0, 0, c.dpr, 0, 0);
    ctx.clearRect(0, 0, c.width, c.height);
    const m = r.matrix(c), h = c.half;
    const settings = useGraph.getState().settings, scale = settings.projector ? PROJECTOR_SCALE : 1;
    const css = { getPropertyValue: themeVar };
    const paper = css.getPropertyValue("--graph"), text = css.getPropertyValue("--text"), muted = css.getPropertyValue("--muted");
    const at = (v: number[]) => project(m, { x: v[0], y: v[1], z: v[2] }, h, c.width, c.height);
    // Text sits on a halo of paper so it reads over surfaces and grid lines.
    ctx.lineJoin = "round";
    ctx.strokeStyle = paper;
    const write = (s: string, x: number, y: number) => { ctx.lineWidth = 3 * scale; ctx.strokeText(s, x, y); ctx.fillText(s, x, y); };
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    const g3 = tickStep(h), step = g3.major;
    const values = settings.axisNumbers && !settings.noAxes3d ? gridValues(-h, h, step).filter((v) => Math.abs(v) > step * 1e-9) : [];
    const names = !settings.noAxes3d && !settings.noAxisNames;
    const axisNames = complexPlaneActive.current ? ["Re", "Im", "z"] : ["x", "y", "z"];
    const placed: { x0: number; x1: number; y0: number; y1: number }[] = [];
    for (const axis of [0, 1, 2]) {
      const unit = (k: number) => [0, 1, 2].map((i) => (i === axis ? k : 0));
      const from = at(unit(-h)), to = at(unit(h));
      // A straight axis projects to a straight line: one direction serves every tick.
      const dx = to.x - from.x, dy = to.y - from.y, length = Math.hypot(dx, dy);
      const name = at(unit(h * 1.1));
      ctx.font = `italic ${17 * scale}px 'Latin Modern'`;
      ctx.fillStyle = text;
      if (names && name.w > 0) {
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
      ctx.fillStyle = muted;
      for (const v of values) {
        if (Math.round(v / step) % every) continue;
        const p = at(unit(v));
        if (p.w <= 0) continue;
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
    geometryMemo.invalidate();
    r.paper = rgb("--graph");
    r.rule = rgb("--rule");
    r.axis = rgb("--axis");
    r.grid = rgb("--grid");
  };

  const setGuides = () => {
    const h = cubeHalf(useGraph.getState().camera.zoom), s = useGraph.getState().settings, step = tickStep(h).major;
    const axes = !s.noAxes3d;
    const ticks = axes && s.axisNumbers ? gridValues(-h, h, step).filter((v) => Math.abs(v) > step * 1e-9) : [];
    renderer.current?.setGuides(h, step, axes && s.grid, ticks, axes, complexPlaneActive.current);
  };
  const guides = () => { setGuides(); schedule(); };

  // While a row is being typed, a half-finished expression (`z=x+`) is an error
  // for a moment. Keep showing that row's last good graph until the edit makes
  // sense again or the editor loses focus, instead of blinking it out and back.
  const held = useRef(new Map<string, RowGeometry>());
  /** Rows currently drawn from held geometry; only they depend on which row has focus. */
  const holding = useRef(0);
  const rebuild = () => {
    const r = renderer.current, res = useScene.getState().result;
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
    setup();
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
    const unregister = registerPlot({ canvases: () => [glCanvas.current!, labelCanvas.current!], built: () => null, transform: () => ({ cx: 0, cy: 0, sx: 1, sy: 1, ...size.current, dpr: pixelRatio() }), paint });
    return () => {
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", restored);
      ro.disconnect(); stopDpr(); off(); unregister(); cancelAnimationFrame(frame.current); renderer.current?.dispose(); renderer.current = null; };
  }, []);

  useEffect(() => {
    complexPlaneActive.current = complexPlane;
    rebuild();
  }, [result, complexPlane]);
  // Camera-only changes do not need a React render or geometry upload.
  useEffect(() => useGraph.subscribe((s, previous) => {
    // Leaving a row that shows its last good graph drops it; other focus moves change nothing drawn.
    if (s.active !== previous.active && holding.current) rebuild();
    const a = s.settings, b = previous.settings;
    if (a.grid !== b.grid || a.gridSpacing !== b.gridSpacing || a.xTickStep !== b.xTickStep || a.axisNumbers !== b.axisNumbers
      || a.noAxes3d !== b.noAxes3d) return guides();
    if (a.projector !== b.projector || a.perspective !== b.perspective || a.translucent !== b.translucent
      || a.noLighting !== b.noLighting || a.noAxisNames !== b.noAxisNames) schedule();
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
  const stopSpin = () => { cancelAnimationFrame(spinFrame.current); spinFrame.current = 0; cancelAnimationFrame(animation.current); animation.current = 0; };
  /** Keep turning at `velocity` until something stops it, as a released drag does in Desmos 3D. */
  const spin = (velocity: number) => {
    stopSpin();
    let last = performance.now();
    const step = (now: number) => {
      const s = useGraph.getState();
      if (!turnable(s.settings)) return stopSpin();
      s.setCamera({ ...s.camera, azimuth: s.camera.azimuth + velocity * (now - last) });
      last = now;
      spinFrame.current = requestAnimationFrame(step);
    };
    spinFrame.current = requestAnimationFrame(step);
  };
  /** Turn smoothly to an orientation, along the shorter way round. */
  const orient = (target: Pick<Camera3D, "azimuth" | "elevation">) => {
    stopSpin();
    const from = useGraph.getState().camera, start = performance.now(), ms = 450;
    const turn = Math.atan2(Math.sin(target.azimuth - from.azimuth), Math.cos(target.azimuth - from.azimuth));
    const step = (now: number) => {
      const u = Math.min(1, (now - start) / ms), ease = u * u * (3 - 2 * u), s = useGraph.getState();
      s.setCamera({ ...s.camera, azimuth: from.azimuth + turn * ease, elevation: from.elevation + (target.elevation - from.elevation) * ease });
      animation.current = u < 1 ? requestAnimationFrame(step) : 0;
    };
    animation.current = requestAnimationFrame(step);
  };
  useEffect(() => stopSpin, []);
  const onDown = (e: React.PointerEvent) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    // A click anywhere stops a spin.
    stopSpin();
    if (useGraph.getState().settings.lockViewport) return;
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
      && turnable(useGraph.getState().settings)) spin(m.velocity);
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
    if (useGraph.getState().settings.lockViewport) return;
    stopSpin();
    useGraph.getState().setCamera(DEFAULT_CAMERA);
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
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      if (!zoomable(useGraph.getState().settings)) return;
      const dy = e.deltaMode === 1 ? e.deltaY * 30 : e.deltaMode === 2 ? e.deltaY * el.clientHeight : e.deltaY;
      // Trackpad pinches arrive as ctrl+wheel with small deltas; they get a higher gain.
      // Hold low-cost frames while wheel events keep arriving; the renderer settles ~150 ms after the last.
      renderer.current?.setInteracting(true);
      renderer.current?.setInteracting(false);
      pending *= Math.exp(-Math.max(-300, Math.min(300, dy)) * (e.ctrlKey ? 0.01 : 0.002));
      // Apply at most once per frame; scene sync schedules the resample.
      if (!wheelFrame) wheelFrame = requestAnimationFrame(() => {
        wheelFrame = 0; zoom(pending); pending = 1;
      });
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => { el.removeEventListener("wheel", wheel); cancelAnimationFrame(wheelFrame); };
  }, []);

  return (
    <div className="relative h-full w-full overflow-hidden bg-graph">
      <div ref={host} tabIndex={0} role="application" aria-label={complexPlane
        ? "3D graph. The real and imaginary axes form the complex plane at height zero. Arrow keys turn the cube."
        : "3D graph. Arrow keys turn the cube; plus and minus zoom."}
        className="absolute inset-0 cursor-grab touch-none outline-none active:cursor-grabbing" onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp} onLostPointerCapture={onUp} onKeyDown={onKey}>
        <canvas ref={glCanvas} className="absolute inset-0 h-full w-full" />
        <canvas ref={labelCanvas} className="pointer-events-none absolute inset-0 h-full w-full" />
      </div>
      <ZoomControls onIn={() => zoom(1.3)} onOut={() => zoom(1 / 1.3)} onHome={home} locked={locked || noZoom}>
        <OrientButton title="Default orientation" disabled={locked || noRotation} onClick={() => orient(DEFAULT_CAMERA)}>
          <path d="M12 3 4 7.5v9L12 21l8-4.5v-9z" /><path d="M4 7.5 12 12l8-4.5M12 12v9" />
        </OrientButton>
        <OrientButton title="Look down the z-axis (xy view)" disabled={locked || noRotation} onClick={() => orient(XY_VIEW)}>
          <rect x="4.5" y="4.5" width="15" height="15" rx="1" /><path d="M12 4.5v15M4.5 12h15" />
        </OrientButton>
      </ZoomControls>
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
