import type { Bounds } from "../engine/viewport";
import type { Pt } from "../lib/types";
import type { Pickable } from "./layers";

type Segment = { a: Pt; b: Pt; owner: string; id: string };
const CELLS = 64;

/** Index in world coordinates: camera motion never rebuilds the index. It is
 * built on the first query, because geometry is replaced far more often (every
 * camera resample and refinement pass) than anyone hovers or clicks a curve. */
export class CurveIndex {
  private buckets = new Map<number, Segment[]>();
  private periodic: Pickable["curves"] = [];
  private long: Segment[] = [];
  private pending: Pickable["curves"] | null;
  constructor(curves: Pickable["curves"], private bounds: Bounds) {
    this.pending = curves;
  }
  private build() {
    const curves = this.pending;
    if (!curves) return;
    this.pending = null;
    this.periodic = curves.filter(curve => curve.periodic);
    for (const curve of curves) for (const path of curve.paths) for (let i = 1; i < path.length; i++) {
      const a = path[i - 1], b = path[i];
      if (!(Number.isFinite(a.x) && Number.isFinite(a.y) && Number.isFinite(b.x) && Number.isFinite(b.y))) continue;
      const segment = { a, b, owner: curve.owner, id: curve.id };
      const [x0, x1, y0, y1] = this.cells(a, b);
      // A long diagonal must not occupy thousands of buckets.
      if ((x1 - x0 + 1) * (y1 - y0 + 1) > 128) { this.long.push(segment); continue; }
      for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) {
        const key = y * CELLS + x, bucket = this.buckets.get(key);
        if (bucket) bucket.push(segment); else this.buckets.set(key, [segment]);
      }
    }
  }
  private cells(a: Pt, b: Pt) {
    const v = this.bounds;
    const cell = (x: number, lo: number, hi: number) => Math.max(0, Math.min(CELLS - 1, Math.floor((x - lo) / (hi - lo) * CELLS)));
    return [cell(Math.min(a.x, b.x), v.x_min, v.x_max), cell(Math.max(a.x, b.x), v.x_min, v.x_max),
      cell(Math.min(a.y, b.y), v.y_min, v.y_max), cell(Math.max(a.y, b.y), v.y_min, v.y_max)];
  }
  /** The nearest point on any curve within `radius` pixels, or on `only` one row's curves. */
  nearest(p: Pt, sx: number, sy: number, radius: number, only?: string): { d: number; p: Pt; owner: string; id: string } | null {
    this.build();
    const [x0, x1, y0, y1] = this.cells({ x: p.x - radius / sx, y: p.y - radius / sy }, { x: p.x + radius / sx, y: p.y + radius / sy });
    let best: { d: number; p: Pt; owner: string; id: string } | null = null;
    let distance = radius * radius;
    // Project onto the nearest member without enumerating the family.
    for (const { periodic, owner, id } of this.periodic) {
      if (only !== undefined && owner !== only) continue;
      const { axis, spacing, offset } = periodic!;
      const delta = (p[axis] - offset) % spacing;
      const shift = Math.round(delta / spacing) * spacing - delta;
      const d = Math.abs(shift * (axis === "x" ? sx : sy));
      if (d * d < distance) {
        distance = d * d;
        best = { d, p: { ...p, [axis]: p[axis] + shift }, owner, id };
      }
    }
    const seen = new Set<Segment>();
    const test = (s: Segment) => {
      if (seen.has(s) || (only !== undefined && s.owner !== only)) return;
      seen.add(s);
      const ax = (s.a.x - p.x) * sx, ay = (s.a.y - p.y) * sy;
      const dx = (s.b.x - s.a.x) * sx, dy = (s.b.y - s.a.y) * sy, length = dx * dx + dy * dy;
      const t = length ? Math.max(0, Math.min(1, -(ax * dx + ay * dy) / length)) : 0;
      const d = (ax + t * dx) ** 2 + (ay + t * dy) ** 2;
      if (d < distance) {
        distance = d;
        best = { d: Math.sqrt(d), p: { x: s.a.x + t * (s.b.x - s.a.x), y: s.a.y + t * (s.b.y - s.a.y) }, owner: s.owner, id: s.id };
      }
    };
    for (const segment of this.long) test(segment);
    for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) {
      for (const segment of this.buckets.get(y * CELLS + x) ?? []) test(segment);
    }
    return best;
  }
}
