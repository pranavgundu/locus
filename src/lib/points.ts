type Bounds = { x_min: number; x_max: number; y_min: number; y_max: number };
import type { GraphOutput, Item, Pt } from "./types";

type PointKind = "x-intercept" | "y-intercept" | "minimum" | "maximum" | "leftmost" | "rightmost" | "intersection";
export type GraphPoint = Pt & { kind: PointKind; ids: string[]; windowX?: number; windowY?: number };
export const POINT_LABELS: Record<PointKind, string> = {
  "x-intercept": "x-intercept", "y-intercept": "y-intercept", minimum: "Local minimum", maximum: "Local maximum", leftmost: "Local leftmost point", rightmost: "Local rightmost point", intersection: "Intersection",
};
type Segment = { a: Pt; b: Pt; id: string };
const MAX_SEGMENTS = 25_000, MAX_COMPARISONS = 200_000, MAX_POINTS = 250, CELLS = 24;
const finite = (p: Pt) => Number.isFinite(p.x) && Number.isFinite(p.y);

/** Zoomed-out features can overlap within the hit radius. Choose the closest
 * dot in screen space rather than whichever feature was discovered first. */
export function nearestImportantPoint(points: GraphPoint[], p: Pt, sx: number, sy: number, radius = 9): GraphPoint | null {
  let nearest: GraphPoint | null = null, distance = radius * radius;
  for (const candidate of points) {
    const d = ((candidate.x - p.x) * sx) ** 2 + ((candidate.y - p.y) * sy) ** 2;
    if (d < distance) { distance = d; nearest = candidate; }
  }
  return nearest;
}

/** Candidates from visible sampled geometry, not equation solutions. The engine
 * confirms function and implicit-curve points (crates/core/src/keypoints.rs).
 * All work is bounded. */
export function importantPoints(graphs: Map<string, GraphOutput>, items: Item[], box: Bounds): { points: GraphPoint[]; limited: boolean } {
  const points: GraphPoint[] = [], segments: Segment[] = [];
  let limited = false;
  const width = box.x_max - box.x_min, height = box.y_max - box.y_min;
  if (!(width > 0 && height > 0 && Number.isFinite(width) && Number.isFinite(height))) return { points, limited };
  const inside = (p: Pt) => finite(p) && p.x >= box.x_min && p.x <= box.x_max && p.y >= box.y_min && p.y <= box.y_max;
  const add = (p: Pt, kind: PointKind, ids: string[], windowX?: number, windowY?: number) => {
    if (!inside(p)) return;
    if (points.some(q => q.kind === kind && q.ids.join() === ids.join() && Math.hypot((q.x - p.x) / width, (q.y - p.y) / height) < 1e-5)) return;
    if (points.length >= MAX_POINTS) { limited = true; return; }
    points.push({ ...p, kind, ids, windowX, windowY });
  };
  // Clip before indexing so offscreen/asymptotic geometry cannot blow up the grid.
  const clip = (a: Pt, b: Pt): [Pt, Pt] | null => {
    const dx = b.x - a.x, dy = b.y - a.y;
    if (!Number.isFinite(dx) || !Number.isFinite(dy)) return null;
    let lo = 0, hi = 1;
    for (const [p, q] of [[-dx, a.x - box.x_min], [dx, box.x_max - a.x], [-dy, a.y - box.y_min], [dy, box.y_max - a.y]]) {
      if (p === 0) { if (q < 0) return null; }
      else if (p < 0) lo = Math.max(lo, q / p);
      else hi = Math.min(hi, q / p);
    }
    return lo <= hi ? [{ x: a.x + lo * dx, y: a.y + lo * dy }, { x: a.x + hi * dx, y: a.y + hi * dy }] : null;
  };
  const addPath = (path: Pt[], id: string, extrema: boolean) => {
    for (let i = 1; i < path.length; i++) {
      if (segments.length >= MAX_SEGMENTS) { limited = true; break; }
      const a = path[i - 1], b = path[i];
      if (!finite(a) || !finite(b)) continue;
      const clipped = clip(a, b);
      if (!clipped) continue;
      const [c, d] = clipped;
      segments.push({ a: c, b: d, id });
      for (const axis of ["x", "y"] as const) {
        const other = axis === "x" ? "y" : "x";
        if (a[other] === b[other] || a[other] * b[other] > 0) continue;
        const t = -a[other] / (b[other] - a[other]);
        if (t >= 0 && t <= 1) add({ x: axis === "y" ? 0 : a.x + t * (b.x - a.x), y: axis === "x" ? 0 : a.y + t * (b.y - a.y) }, `${axis}-intercept`, [id], Math.abs(b.x-a.x), Math.abs(b.y-a.y));
      }
      if (!extrema || i + 1 >= path.length) continue;
      const c0 = path[i + 1];
      if (!finite(c0) || !inside(b)) continue;
      const extremum = (major: "x" | "y", kindMin: PointKind, kindMax: PointKind) => {
        const minor = major === "x" ? "y" : "x";
        const leftDx = b[major] - a[major], rightDx = c0[major] - b[major];
        if (leftDx * rightDx <= 0) return;
        const left = (b[minor] - a[minor]) / leftDx, right = (c0[minor] - b[minor]) / rightDx;
        if (left * right > 0 || (left === 0 && right === 0)) return;
        const curvature = (right - left) / (c0[major] - a[major]);
        if (!Number.isFinite(curvature) || curvature === 0) return;
        const slopeAtB = left + curvature * leftDx;
        const offset = -slopeAtB / (2 * curvature), coordinate = b[major] + offset;
        if (coordinate < Math.min(a[major], c0[major]) || coordinate > Math.max(a[major], c0[major])) return;
        const other = b[minor] + slopeAtB * offset + curvature * offset * offset;
        const p = major === "x" ? { x: coordinate, y: other } : { x: other, y: coordinate };
        const wx = Math.max(Math.abs(a.x-b.x),Math.abs(c0.x-b.x),Math.abs(p.x-b.x));
        const wy = Math.max(Math.abs(a.y-b.y),Math.abs(c0.y-b.y),Math.abs(p.y-b.y));
        add(p, curvature > 0 ? kindMin : kindMax, [id], wx, wy);
        if (major === "x" && Math.abs(p.y) < height * 1e-9) add({ x: p.x, y: 0 }, "x-intercept", [id], wx, wy);
        if (major === "y" && Math.abs(p.x) < width * 1e-9) add({ x: 0, y: p.y }, "y-intercept", [id], wx, wy);
      };
      extremum("x", "minimum", "maximum");
      extremum("y", "leftmost", "rightmost");
    }
  };
  for (const item of items) {
    if (item.hidden || item.kind !== "expression") continue;
    const graph = graphs.get(item.id);
    if (!graph) continue;
    for (const path of graph.segments) addPath(path, item.id, true);
    // Contours carry x = f(y) and other implicit curves; their turning points count too.
    for (const path of graph.contours) addPath(path, item.id, true);
    // Contours already contain the geometry of styled_contours; don't count twice.
    for (const family of graph.periodic_lines ?? []) {
      const low = family.axis === "x" ? box.x_min : box.y_min;
      const high = family.axis === "x" ? box.x_max : box.y_max;
      const first = Math.ceil((low - family.offset) / family.spacing), last = Math.floor((high - family.offset) / family.spacing);
      const count = last - first + 1;
      if (!(family.spacing > 0) || !Number.isFinite(count) || count > 100 || !Number.isSafeInteger(first) || !Number.isSafeInteger(last)) { limited = true; continue; }
      for (let k = first; k <= last; k++) {
        const value = family.offset + k * family.spacing;
        addPath(family.axis === "x" ? [{ x: value, y: box.y_min }, { x: value, y: box.y_max }] : [{ x: box.x_min, y: value }, { x: box.x_max, y: value }], item.id, false);
      }
    }
  }
  const cell = (v: number, low: number, span: number) => Math.max(0, Math.min(CELLS - 1, Math.floor((v - low) / span * CELLS)));
  const grid = new Map<number, Map<string, number[]>>();
  const overlaps = new Map<string, Segment[]>();
  const finish = () => {
    const isolated = points.filter(p => p.kind !== "intersection" || !(overlaps.get(JSON.stringify(p.ids)) ?? []).some(s => {
      const dx = (s.b.x - s.a.x) / width, dy = (s.b.y - s.a.y) / height;
      const px = (p.x - s.a.x) / width, py = (p.y - s.a.y) / height;
      const length = Math.hypot(dx, dy), dot = px * dx + py * dy;
      return Math.abs(px * dy - py * dx) <= 1e-10 * length && dot >= -1e-10 * length && dot <= length * length + 1e-10 * length;
    }));
    isolated.sort((a, b) => a.x - b.x || a.y - b.y || a.kind.localeCompare(b.kind));
    return { points: isolated, limited };
  };
  let comparisons = 0;
  for (let i = 0; i < segments.length; i++) {
    const s = segments[i], seen = new Set<number>();
    const x0 = cell(Math.min(s.a.x, s.b.x), box.x_min, width), x1 = cell(Math.max(s.a.x, s.b.x), box.x_min, width);
    const y0 = cell(Math.min(s.a.y, s.b.y), box.y_min, height), y1 = cell(Math.max(s.a.y, s.b.y), box.y_min, height);
    for (let x = x0; x <= x1; x++) for (let y = y0; y <= y1; y++) {
      const key = x + y * CELLS, bucket = grid.get(key) ?? new Map<string, number[]>();
      for (const [id, indices] of bucket) {
        if (id === s.id) continue;
        for (const j of indices) {
          const t = segments[j];
          if (seen.has(j)) continue;
          seen.add(j);
          if (++comparisons > MAX_COMPARISONS) { limited = true; return finish(); }
          // Normalize to the viewport for stable arithmetic at different zoom levels.
          const rx = (s.b.x - s.a.x) / width, ry = (s.b.y - s.a.y) / height;
          const sx = (t.b.x - t.a.x) / width, sy = (t.b.y - t.a.y) / height;
          const denominator = rx * sy - ry * sx;
          const qx = (t.a.x - s.a.x) / width, qy = (t.a.y - s.a.y) / height;
          if (Math.abs(denominator) <= 1e-12 * Math.hypot(rx, ry) * Math.hypot(sx, sy)) {
            const length2 = rx * rx + ry * ry;
            if (length2 > 0 && Math.abs(qx * ry - qy * rx) <= 1e-12 * Math.sqrt(length2)) {
              const start = (qx * rx + qy * ry) / length2, end = start + (sx * rx + sy * ry) / length2;
              const lo = Math.max(0, Math.min(start, end)), hi = Math.min(1, Math.max(start, end));
              if (hi - lo > 1e-10) {
                const key = JSON.stringify([s.id, t.id].sort()), paths = overlaps.get(key) ?? [];
                paths.push({ id: s.id, a: { x: s.a.x + lo * (s.b.x - s.a.x), y: s.a.y + lo * (s.b.y - s.a.y) }, b: { x: s.a.x + hi * (s.b.x - s.a.x), y: s.a.y + hi * (s.b.y - s.a.y) } });
                overlaps.set(key, paths);
              }
            }
            continue;
          }
          const u = (qx * sy - qy * sx) / denominator, v = (qx * ry - qy * rx) / denominator;
          if (u >= -1e-9 && u <= 1 + 1e-9 && v >= -1e-9 && v <= 1 + 1e-9) {
            // The crossing lies on both segments, so the shorter one bounds the search: a straight line is one
            // segment as wide as the view, and searching all of it finds the same crossing twice.
            add({ x: s.a.x + u * (s.b.x - s.a.x), y: s.a.y + u * (s.b.y - s.a.y) }, "intersection", [s.id, t.id].sort(), Math.min(Math.abs(s.b.x-s.a.x),Math.abs(t.b.x-t.a.x)),Math.min(Math.abs(s.b.y-s.a.y),Math.abs(t.b.y-t.a.y)));
          }
        }
      }
      const own = bucket.get(s.id) ?? [];
      own.push(i); bucket.set(s.id, own); grid.set(key, bucket);
    }
  }
  return finish();
}
