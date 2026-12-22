import { formatKeyCoordinate } from "../lib/format";
import { type GraphPoint } from "../lib/points";
import type { GraphOutput, Pt } from "../lib/types";

type Box = { x_min: number; x_max: number; y_min: number; y_max: number };

/** Steps along a curve that span the view: each keystroke moves about this fraction of its size. */
export const TRACE_STEPS = 60;

const finite = (p: Pt) => Number.isFinite(p.x) && Number.isFinite(p.y);

/** The visible, ordered points of a row's graphs for tracing by keyboard: a function's samples left to right,
 *  a parametric or implicit curve along its path. Thinned to about `steps` across the view, ends kept.
 *  Empty when the graph draws no polyline (shader-drawn curves, shading). */
export function tracePath(graphs: GraphOutput[], box: Box, steps = TRACE_STEPS): Pt[] {
  const width = box.x_max - box.x_min, height = box.y_max - box.y_min;
  if (!(width > 0 && height > 0)) return [];
  const gap = (a: Pt, b: Pt) => Math.hypot((b.x - a.x) / width, (b.y - a.y) / height);
  const step = 1 / steps;
  // The engine samples past the view, and a straight line is one long edge: clip each edge to the view.
  const clip = (a: Pt, b: Pt): [Pt, Pt] | null => {
    const dx = b.x - a.x, dy = b.y - a.y;
    let lo = 0, hi = 1;
    for (const [p, q] of [[-dx, a.x - box.x_min], [dx, box.x_max - a.x], [-dy, a.y - box.y_min], [dy, box.y_max - a.y]]) {
      if (p === 0) { if (q < 0) return null; }
      else if (p < 0) lo = Math.max(lo, q / p);
      else hi = Math.min(hi, q / p);
    }
    return lo <= hi ? [{ x: a.x + lo * dx, y: a.y + lo * dy }, { x: a.x + hi * dx, y: a.y + hi * dy }] : null;
  };
  const out: Pt[] = [];
  const emit = (p: Pt) => { if (!out.length || gap(out[out.length - 1], p) > 1e-9) out.push(p); };
  for (const graph of graphs) {
    const paths = graph.segments.length ? graph.segments : graph.contours.length ? graph.contours : [graph.points];
    for (const path of paths) {
      let skipped: Pt | undefined;
      for (let i = path.length > 1 ? 1 : 0; i < path.length; i++) {
        const a = path.length > 1 ? path[i - 1] : path[0], b = path[i];
        if (!finite(a) || !finite(b)) { skipped = undefined; continue; }
        const clipped = clip(a, b);
        if (!clipped) { skipped = undefined; continue; }
        const [c, d] = clipped, n = Math.ceil(gap(c, d) / step);
        // A vertex too close to the last kept point is held back, so the curve's end is still reached.
        if (!out.length || gap(out[out.length - 1], c) >= step) { emit(c); skipped = undefined; }
        for (let k = 1; k < n; k++) emit({ x: c.x + (d.x - c.x) * k / n, y: c.y + (d.y - c.y) * k / n });
        if (out.length && gap(out[out.length - 1], d) >= step) { emit(d); skipped = undefined; } else skipped = d;
      }
      if (skipped) emit(skipped);
    }
  }
  return out;
}

/** The index of the path point nearest `x`, the starting place for a trace. */
export function nearestIndex(path: Pt[], x: number): number {
  let best = 0;
  for (let i = 1; i < path.length; i++) if (Math.abs(path[i].x - x) < Math.abs(path[best].x - x)) best = i;
  return best;
}

/** The index of the path point nearest `p` as seen in `view`, for taking up a trace again after the view changed. */
export function nearestStep(path: Pt[], p: Pt, view: { xMin: number; xMax: number; yMin: number; yMax: number }): number {
  const away = (q: Pt) => Math.hypot((q.x - p.x) / (view.xMax - view.xMin), (q.y - p.y) / (view.yMax - view.yMin));
  // Out of view, the same x is the best guess at the same place on the curve.
  return p.x >= view.xMin && p.x <= view.xMax && p.y >= view.yMin && p.y <= view.yMax
    ? path.reduce((best, q, i) => (away(q) < away(path[best]) ? i : best), 0) : nearestIndex(path, p.x);
}

/** Move `delta` steps along the path, stopping at its ends. */
export const stepIndex = (path: Pt[], index: number, delta: number) => Math.max(0, Math.min(path.length - 1, index + delta));

/** The key point after (`dir` 1) or before (-1) `x`, in x order; null past the last one. */
export function neighbourKey(points: GraphPoint[], x: number, dir: 1 | -1): GraphPoint | null {
  const sorted = [...points].sort((a, b) => a.x - b.x || a.y - b.y);
  const eps = 1e-9 * Math.max(1, Math.abs(x));
  return (dir === 1 ? sorted.find(p => p.x > x + eps) : [...sorted].reverse().find(p => p.x < x - eps)) ?? null;
}

type Format = { decimals: number; radians: boolean };
/** A number as it should be spoken: no minus glyph, which readers skip. */
export const spoken = (n: number, f: Format) => formatKeyCoordinate(n, f.decimals, f.radians).replace("−", "minus ");
export const spokenPoint = (p: Pt, f: Format) => `x ${spoken(p.x, f)}, y ${spoken(p.y, f)}`;

/** A row's LaTeX in words a screen reader can say: commands and braces dropped, operators named. */
export function plainLatex(latex: string): string {
  return latex.replace(/\\(?:left|right)/g, "").replace(/\\cdot/g, " times ").replace(/\\frac\{([^{}]*)\}\{([^{}]*)\}/g, "$1 over $2")
    .replace(/\^\{?2\}?/g, " squared").replace(/\^\{?3\}?/g, " cubed").replace(/\^\{([^{}]*)\}/g, " to the power $1 ").replace(/\^(\w)/g, " to the power $1 ")
    .replace(/\\sqrt\{([^{}]*)\}/g, "square root of $1").replace(/\\operatorname\{([^{}]*)\}/g, "$1").replace(/\\([a-zA-Z]+)/g, "$1")
    .replace(/[{}]/g, "").replace(/-/g, " minus ").replace(/\+/g, " plus ").replace(/=/g, " equals ").replace(/\s+/g, " ").trim();
}

const MAX_LISTED = 4;
const list = (one: string, many: string, items: string[]) => items.length
  ? `${items.length === 1 ? one : many}: ${items.slice(0, MAX_LISTED).join("; ")}${items.length > MAX_LISTED ? `; and ${items.length - MAX_LISTED} more` : ""}.` : "";

/** A spoken summary of what the view shows of a curve: its extent, and its intercepts and turning points
 *  from the engine's key points. Only what is in view is described, and it says so. */
export function summarize(args: { name: string; path: Pt[]; keyPoints: GraphPoint[]; format: Format }): string {
  const { name, path, keyPoints, format } = args;
  if (!path.length) return `${name}. This curve cannot be traced with the keyboard: it has no sampled points in view.`;
  // The path is thinned, so a turning point can lie just past its samples: the exact key points count too.
  const xs = [...path, ...keyPoints].map(p => p.x), ys = [...path, ...keyPoints].map(p => p.y);
  const lo = (v: number[]) => v.reduce((a, b) => Math.min(a, b)), hi = (v: number[]) => v.reduce((a, b) => Math.max(a, b));
  const at = (p: Pt) => `x ${spoken(p.x, format)}, y ${spoken(p.y, format)}`;
  const of = (kind: GraphPoint["kind"]) => keyPoints.filter(p => p.kind === kind).sort((a, b) => a.x - b.x);
  const parts = [
    `${name}. In view, x runs from ${spoken(lo(xs), format)} to ${spoken(hi(xs), format)}, and y from ${spoken(lo(ys), format)} to ${spoken(hi(ys), format)}.`,
    list("x-intercept at x", "x-intercepts at x", of("x-intercept").map(p => spoken(p.x, format))),
    list("y-intercept at y", "y-intercepts at y", of("y-intercept").map(p => spoken(p.y, format))),
    list("local minimum at", "local minima at", of("minimum").map(at)),
    list("local maximum at", "local maxima at", of("maximum").map(at)),
  ].filter(Boolean);
  if (parts.length === 1) parts.push("No intercepts or turning points in view.");
  return parts.join(" ");
}
