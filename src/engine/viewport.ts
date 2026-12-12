import type { View2D } from "../state/model";

export type Bounds = { x_min: number; x_max: number; y_min: number; y_max: number };

/** The sampled window includes a 25% margin on each side of the actual view.
 * Resample once half a margin is used, before blank edges can show. */
export function needsSampling(view: View2D, bounds: Bounds | undefined) {
  if (!bounds) return true;
  const mx = (bounds.x_max - bounds.x_min) / 12, my = (bounds.y_max - bounds.y_min) / 12;
  if (view.xMin < bounds.x_min + mx || view.xMax > bounds.x_max - mx || view.yMin < bounds.y_min + my || view.yMax > bounds.y_max - my) return true;
  const xRatio = (view.xMax - view.xMin) / ((bounds.x_max - bounds.x_min) / 1.5);
  const yRatio = (view.yMax - view.yMin) / ((bounds.y_max - bounds.y_min) / 1.5);
  return Math.abs(Math.log(xRatio)) > 0.08 || Math.abs(Math.log(yRatio)) > 0.08;
}

/** Smallest power of two >= h. During a live 3D zoom the scene is sampled on this
 * tier, so a whole octave of wheel ticks reuses one sample (the shaders clip to
 * the exact cube). Exact at powers of two despite log2 rounding. */
export function tierHalf(h: number) {
  if (!(h > 0) || !Number.isFinite(h)) return h;
  let e = Math.ceil(Math.log2(h));
  while (2 ** e < h) e++;
  while (2 ** (e - 1) >= h) e--;
  return 2 ** e;
}

/** Half-size of the cube a 3D pass samples: the tier while the zoom is live, the exact cube once settled. */
export const sampleHalf = (h: number, settled: boolean) => settled ? h : tierHalf(h);

/** Does the current 3D result need a new sample for a cube of half-size `h`?
 * Settled: only an exact, full-density result will do. Live: any result that covers
 * the cube without being coarser than the tier will do. */
export function cubeNeedsSample(result: { half: number; live: boolean } | undefined, h: number, settled: boolean) {
  if (!result) return true;
  if (settled) return result.live || result.half !== h;
  return result.half < h || result.half > tierHalf(h);
}

/** Fraction of the rest-state work a live 3D pass does (as PREVIEW_DENSITY does for sliders). */
export const LIVE_LOD = 0.25;

/** Per-axis density multipliers for a pass sampled on a cube of half-size `sampled` that
 * is displayed at half-size `h`. `lod` is the work fraction; each family scales by the
 * root matching its dimension (samples linearly, surface grids by sqrt, implicit
 * volumes by cbrt) and by sampled/h so on-screen cell size matches the rest state.
 * Never above 1: a live pass is not denser than a settled one. Settled passes get exactly 1. */
export function lodScale(settled: boolean, sampled: number, h: number, lod = LIVE_LOD) {
  if (settled) return { samples: 1, grid: 1, volume: 1 };
  const ratio = h > 0 ? Math.max(1, sampled / h) : 1;
  const f = (root: number) => Math.min(1, lod ** (1 / root) * ratio);
  return { samples: f(1), grid: f(2), volume: f(3) };
}
