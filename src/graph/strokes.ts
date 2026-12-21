import type { Bounds } from "../engine/viewport";
import { clipPaths } from "../engine/refinement";
import type { Pt } from "../lib/types";

/** Screen-error-bounded simplification, performed once per upload, not per frame.
 * Sampling density is not a useful GPU tessellation density: thousands of
 * overlapping subpixel capsules cost fill rate without adding visible detail.
 */
export function simplifyStroke(path: Pt[], sx: number, sy: number, tolerance = 0.15): Pt[] {
  if (path.length <= 2 || !(sx > 0 && sy > 0 && tolerance > 0)) return path;
  const keep = new Uint8Array(path.length);
  keep[0] = keep[path.length - 1] = 1;
  const work = [0, path.length - 1];
  let checks = 0;
  while (work.length) {
    const end = work.pop()!, start = work.pop()!;
    const a = path[start], b = path[end];
    const dx = (b.x - a.x) * sx, dy = (b.y - a.y) * sy, length = dx * dx + dy * dy;
    let furthest = -1, distance = 1;
    for (let i = start + 1; i < end; i++) {
      // A pathological oscillatory stroke must not turn simplification into
      // quadratic main-thread work. Returning the original is always safe.
      if (++checks > 250_000) return path;
      const x = (path[i].x - a.x) * sx, y = (path[i].y - a.y) * sy;
      const t = length ? Math.max(0, Math.min(1, (x * dx + y * dy) / length)) : 0;
      let d = ((x - t * dx) ** 2 + (y - t * dy) ** 2) / (tolerance * tolerance);
      const c = path[i].c;
      if (a.c && b.c && c) {
        for (let channel = 0; channel < 4; channel++) {
          const lo = a.c[channel] ?? 1, hi = b.c[channel] ?? 1;
          d = Math.max(d, 255 * Math.abs((c[channel] ?? 1) - (lo + (hi - lo) * t)));
        }
      } else if ((!a.c !== !b.c) || (!a.c !== !c)) d = Math.max(d, 2);
      if (d > distance) { distance = d; furthest = i; }
    }
    if (furthest !== -1) {
      keep[furthest] = 1;
      work.push(start, furthest, furthest, end);
    }
  }
  return path.filter((_, i) => keep[i]);
}

/** Clip in double precision before float32 upload. Offscreen quadratic values
 * may be trillions of screen pixels away, which destabilizes expanded GPU quads.
 * Include a stroke margin so clipping cannot expose round caps on screen.
 */
export function prepareStrokes(paths: Pt[][], bounds: Bounds, sx: number, sy: number, tolerance = 0.15, margin = 16): Pt[][] {
  const finite: Pt[][] = [];
  for (const path of paths) {
    let run: Pt[] = [];
    for (const point of path) {
      if (Number.isFinite(point.x) && Number.isFinite(point.y)) run.push(point);
      else { if (run.length > 1) finite.push(run); run = []; }
    }
    if (run.length > 1) finite.push(run);
  }
  const box = { x_min: bounds.x_min - margin / sx, x_max: bounds.x_max + margin / sx,
    y_min: bounds.y_min - margin / sy, y_max: bounds.y_max + margin / sy };
  return clipPaths(finite, box).map(path => simplifyStroke(path, sx, sy, tolerance));
}
