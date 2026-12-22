import type { Pt3 } from "../lib/types";
import type { SurfaceMesh } from "../engine/mesh";

/** Coordinate that stays constant along a line: `z` for contours, `x` or `y` for vertical cross-sections. */
export type Axis = "x" | "y" | "z";

/** The most lines a surface can ask for. */
export const MAX_CONTOURS = 40;

const OFFSET = { x: 0, y: 1, z: 2 } as const;

/** `count` evenly spaced values strictly between the lowest and highest visible part of the mesh along
 * `axis`. The mesh runs past the box (`z=x^2` climbs to 25 in a box that ends at 5): `half` keeps
 * the levels to what the box shows, and leaves out triangles that lie wholly outside it. */
export function contourLevels(mesh: Pick<SurfaceMesh, "positions">, count: number, axis: Axis = "z", half = Infinity): number[] {
  const n = Math.min(MAX_CONTOURS, Math.floor(count));
  if (!(n > 0)) return [];
  const p = mesh.positions, o = OFFSET[axis];
  let lo = Infinity, hi = -Infinity;
  triangles: for (let t = 0; t + 9 <= p.length; t += 9) {
    for (let k = 0; k < 3; k++) {
      const a = p[t + k], b = p[t + 3 + k], c = p[t + 6 + k];
      if (Math.min(a, b, c) > half || Math.max(a, b, c) < -half) continue triangles;
    }
    for (let i = t + o; i < t + 9; i += 3) {
      const c = p[i];
      if (!Number.isFinite(c)) continue;
      if (c < lo) lo = c;
      if (c > hi) hi = c;
    }
  }
  lo = Math.max(lo, -half); hi = Math.min(hi, half);
  if (!(hi > lo)) return [];
  return Array.from({ length: n }, (_, i) => lo + ((hi - lo) * (i + 1)) / (n + 1));
}

/**
 * Curves where `axis` equals each level, found by marching triangles. With `z`
 * these are horizontal contour lines; with `x` or `y` they are vertical
 * cross-sections. Each triangle the plane crosses contributes one two-point
 * segment whose ends lie on its edges, so the lines sit exactly on the surface.
 */
export function surfaceContours(mesh: Pick<SurfaceMesh, "positions">, count: number, axis: Axis = "z", half = Infinity): Pt3[][] {
  const out: Pt3[][] = [];
  const p = mesh.positions, o = OFFSET[axis];
  const cross = (a: number, b: number, c: number): Pt3 => {
    const t = (c - p[a + o]) / (p[b + o] - p[a + o]);
    const q = { x: p[a] + (p[b] - p[a]) * t, y: p[a + 1] + (p[b + 1] - p[a + 1]) * t, z: p[a + 2] + (p[b + 2] - p[a + 2]) * t };
    q[axis] = c;
    return q;
  };
  for (const c of contourLevels(mesh, count, axis, half)) {
    for (let t = 0; t + 9 <= p.length; t += 9) {
      const v = [t, t + 3, t + 6];
      if (!Number.isFinite(p[v[0] + o] + p[v[1] + o] + p[v[2] + o])) continue;
      // A vertex exactly on the level counts as above it, so shared corners
      // never produce zero-length or doubled segments.
      const up = v.map((k) => p[k + o] >= c);
      if (up[0] === up[1] && up[1] === up[2]) continue;
      const hits: Pt3[] = [];
      for (const [i, j] of [[0, 1], [1, 2], [2, 0]] as const)
        if (up[i] !== up[j]) hits.push(cross(v[i], v[j], c));
      if (hits.length === 2) out.push(hits);
    }
  }
  return out;
}
