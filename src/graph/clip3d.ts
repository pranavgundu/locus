import type { Pt3 } from "../lib/types";

/** Clip in double precision before GPU upload; interpolation from the nearer
 * endpoint avoids cancellation when a curve has a huge offscreen tail. */
export function clipSegment3D(a: Pt3, b: Pt3, half: number): [Pt3, Pt3] | null {
  if (!(half > 0 && Number.isFinite(half)) || ![a.x, a.y, a.z, b.x, b.y, b.z].every(Number.isFinite)) return null;
  let lo = 0, hi = 1;
  let loFaces: Partial<Pt3> = {}, hiFaces: Partial<Pt3> = {};
  const d = { x: b.x - a.x, y: b.y - a.y, z: b.z - a.z };
  for (const axis of ["x", "y", "z"] as const) {
    if (!d[axis]) { if (Math.abs(a[axis]) > half) return null; continue; }
    const t0 = (-half - a[axis]) / d[axis], t1 = (half - a[axis]) / d[axis];
    const near = Math.min(t0, t1), far = Math.max(t0, t1);
    if (near >= lo) {
      if (near > lo) loFaces = {};
      lo = near; loFaces[axis] = d[axis] > 0 ? -half : half;
    }
    if (far <= hi) {
      if (far < hi) hiFaces = {};
      hi = far; hiFaces[axis] = d[axis] > 0 ? half : -half;
    }
    if (lo > hi) return null;
  }
  const at = (t: number): Pt3 => {
    const coord = (axis: "x" | "y" | "z") => Math.max(-half, Math.min(half,
      t <= 0.5 ? a[axis] + t * d[axis] : b[axis] - (1 - t) * d[axis]));
    return { x: coord("x"), y: coord("y"), z: coord("z") };
  };
  return [{ ...at(lo), ...loFaces }, { ...at(hi), ...hiFaces }];
}
