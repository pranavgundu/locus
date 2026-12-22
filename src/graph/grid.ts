/**
 * Pure decisions for reusing the previous grid bitmap while panning.
 *
 * The grid is a function of the view. When only the view centre moves (scale, size, settings,
 * theme and pixel ratio unchanged) every line and label moves rigidly by (dx, dy) screen
 * pixels. If that shift is a whole number of device pixels, the previous bitmap shifted by it
 * is exactly what a fresh draw would produce away from the edges, so only the edges need
 * drawing again. Anything else (zoom, fractional shift, key change) falls back to a full draw.
 */

export type Rect = { x: number; y: number; w: number; h: number };

/** Largest distance from a whole pixel that still counts as a whole-pixel shift. */
export const SHIFT_EPS = 1e-6;
/** The shifted bitmap must keep at least this share of the canvas to beat a full redraw. */
export const MIN_KEPT_FRACTION = 0.4;

/** Whether two cache keys are element-wise identical (`Object.is`). */
export function sameKey(a: readonly unknown[] | null | undefined, b: readonly unknown[] | null | undefined): boolean {
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (!Object.is(a[i], b[i])) return false;
  return true;
}

/**
 * The shift, in CSS pixels, that carries content drawn for centre `prev` to centre `next`, or
 * null when it is not a whole number of both CSS and device pixels. Screen y grows downward,
 * so a larger world y moves content up.
 */
export function integerShift(prev: { cx: number; cy: number }, next: { cx: number; cy: number }, sx: number, sy: number, dpr: number): { dx: number; dy: number } | null {
  const fx = (prev.cx - next.cx) * sx, fy = (next.cy - prev.cy) * sy;
  if (![fx, fy, dpr].every(Number.isFinite) || !Number.isInteger(dpr)) return null;
  const dx = Math.round(fx), dy = Math.round(fy);
  if (Math.abs(fx - dx) > SHIFT_EPS || Math.abs(fy - dy) > SHIFT_EPS) return null;
  return { dx: dx + 0, dy: dy + 0 }; // + 0 turns -0 into 0
}

/** Regions of the new frame that the shifted bitmap does not cover. */
export function exposedStrips(dx: number, dy: number, w: number, h: number): Rect[] {
  const strips: Rect[] = [];
  if (dx > 0) strips.push({ x: 0, y: 0, w: dx, h });
  else if (dx < 0) strips.push({ x: w + dx, y: 0, w: -dx, h });
  if (dy > 0) strips.push({ x: 0, y: 0, w, h: dy });
  else if (dy < 0) strips.push({ x: 0, y: h + dy, w, h: -dy });
  return strips;
}

/** The part of the new frame kept from the old bitmap: shifted canvas minus a margin all round. */
export function preservedRect(dx: number, dy: number, w: number, h: number, margin: number): Rect | null {
  const x0 = Math.max(0, dx) + margin, x1 = Math.min(w, w + dx) - margin;
  const y0 = Math.max(0, dy) + margin, y1 = Math.min(h, h + dy) - margin;
  return x1 > x0 && y1 > y0 ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : null;
}

export type GridPlan =
  | { kind: "full" }
  /** Same picture as already on the canvas: nothing to draw. */
  | { kind: "skip" }
  /** Copy the old bitmap by (dx, dy) CSS px, then draw `redraw` again (union of rects). */
  | { kind: "shift"; dx: number; dy: number; redraw: Rect[] };

export type GridPlanInput = {
  prevKey: readonly unknown[] | null;
  key: readonly unknown[];
  prev: { cx: number; cy: number } | null;
  next: { cx: number; cy: number };
  sx: number;
  sy: number;
  width: number;
  height: number;
  dpr: number;
  /** Whether the layout is translation-invariant (origin on screen in both frames, no clipping modes). */
  rigid: boolean;
  /** Pixels at each edge that always get redrawn: label overhang, cull zones, pinned items. */
  margin: () => number;
  /** Whether any line position in the new frame sits within float noise of a .5 rounding tie. */
  hasTie?: () => boolean;
};

/** Whether `v` is within `eps` of a half-way value, where Math.round could land either way. */
export function nearRoundingTie(v: number, eps = SHIFT_EPS): boolean {
  return Number.isFinite(v) && Math.abs(v - Math.floor(v) - 0.5) < eps;
}

export function planGrid(input: GridPlanInput): GridPlan {
  const { prev, next, width, height } = input;
  if (!prev || !input.rigid || !sameKey(input.prevKey, input.key)) return { kind: "full" };
  const shift = integerShift(prev, next, input.sx, input.sy, input.dpr);
  if (!shift) return { kind: "full" };
  const { dx, dy } = shift;
  const exact = prev.cx === next.cx && prev.cy === next.cy;
  if (dx === 0 && dy === 0 && exact) return { kind: "skip" };
  // Lines are drawn at Math.round(x) + 0.5; float noise in the shift could flip a tie between
  // the kept bitmap and a fresh draw, so such frames are drawn in full.
  if (input.hasTie?.()) return { kind: "full" };
  if (dx === 0 && dy === 0) return { kind: "skip" };
  const m = Math.ceil(input.margin());
  const keep = preservedRect(dx, dy, width, height, m);
  if (!keep || keep.w * keep.h < MIN_KEPT_FRACTION * width * height) return { kind: "full" };
  const redraw: Rect[] = [
    { x: 0, y: 0, w: width, h: m }, { x: 0, y: height - m, w: width, h: m },
    { x: 0, y: 0, w: m, h: height }, { x: width - m, y: 0, w: m, h: height },
  ];
  for (const s of exposedStrips(dx, dy, width, height)) {
    // Grow each strip toward the kept side by the margin.
    redraw.push(s.w < width ? { x: dx > 0 ? s.x : s.x - m, y: s.y, w: s.w + m, h: s.h } : { x: s.x, y: dy > 0 ? s.y : s.y - m, w: s.w, h: s.h + m });
  }
  return { kind: "shift", dx, dy, redraw };
}

const widths = new Map<string, number>();
/** Text measured before its font arrived has the wrong width. */
export const forgetWidths = () => widths.clear();
let ruler: CanvasRenderingContext2D | null = null;
/** The width of page text in the graph's own face, in CSS pixels. */
export function labelWidth(text: string, size: number, italic = false): number {
  ruler ??= document.createElement("canvas").getContext("2d")!;
  ruler.font = `${italic ? "italic " : ""}${size}px 'Latin Modern', serif`;
  return textWidth(ruler, text);
}
/** Text width memoised per (font, string); tick labels repeat on every paint. */
export function textWidth(ctx: Pick<CanvasRenderingContext2D, "font" | "measureText">, text: string): number {
  const key = `${ctx.font}|${text}`;
  let w = widths.get(key);
  if (w === undefined) {
    if (widths.size > 4000) widths.clear();
    widths.set(key, (w = ctx.measureText(text).width));
  }
  return w;
}

export type SettleAction = "keep" | "clear" | "arm";

/**
 * Tracks what the grid canvas shows and what the full-redraw settle timer should do. A skipped
 * frame draws nothing, so it must leave a pending settle timer alone; any other frame replaces
 * the picture, so it cancels the timer, and a shifted one arms it again.
 */
export class GridTracker {
  private state: { key: readonly unknown[]; cx: number; cy: number; rigid: boolean } | null = null;

  decide(input: Omit<GridPlanInput, "prevKey" | "prev"> & { force?: boolean }): { plan: GridPlan; timer: SettleAction } {
    const prev = this.state;
    const plan: GridPlan = input.force ? { kind: "full" } : planGrid({ ...input, prevKey: prev?.key ?? null, prev, rigid: input.rigid && !!prev?.rigid });
    if (plan.kind === "skip") return { plan, timer: "keep" };
    this.state = null; // a draw that throws must not leave a cache entry
    return { plan, timer: plan.kind === "shift" ? "arm" : "clear" };
  }

  /** Records what was drawn, for the next decision. */
  commit(key: readonly unknown[], cx: number, cy: number, rigid: boolean) { this.state = { key, cx, cy, rigid }; }
}
