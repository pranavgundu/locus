/** Pure helpers for the 2D renderer's GL state shadowing, buffer pooling and resolution control. */

/**
 * Compare `values` with the float32 shadow stored at `shadow`; copy them in and return true
 * when any differ (the caller then issues the GL call). NaN never compares equal, so it is
 * always re-sent. Values are compared after float32 rounding, which is what the GPU keeps.
 */
export function shadowUpdate(shadow: Float32Array, ...values: number[]): boolean {
  let changed = false;
  for (let i = 0; i < values.length; i++) {
    const v = Math.fround(values[i]);
    if (shadow[i] !== v) {
      shadow[i] = v;
      changed = true;
    }
  }
  return changed;
}

/** A shadow that reads as "never set" (NaN) so the first update always reports a change. */
export function freshShadow(n: number): Float32Array {
  return new Float32Array(n).fill(NaN);
}

/** Buffer capacity (in float32 elements) for `n` elements: next power of two, at least 256. */
export function poolCapacity(n: number): number {
  let c = 256;
  while (c < n) c *= 2;
  return c;
}

/** Index of the smallest pooled capacity that fits `n` and is at most 4x oversized, or -1. */
export function pickPooled(capacities: readonly number[], n: number): number {
  let best = -1;
  for (let i = 0; i < capacities.length; i++) {
    const c = capacities[i];
    if (c >= n && c <= Math.max(256, n) * 4 && (best < 0 || c < capacities[best])) best = i;
  }
  return best;
}

export const MIN_SCALE = 0.25;
export const SCALE_STEP = 1 / 8;

/**
 * One step of the moving-view resolution controller. `ema` is the smoothed GPU frame time at
 * resolution `used`; cost scales with pixels, so the fitting scale is used * sqrt(target/ema).
 * Shrinks immediately when over budget, grows one step after `goodFrames` frames of headroom.
 * Output is quantised to SCALE_STEP so offscreen targets are not reallocated every frame.
 */
export function stepScale(
  scale: number,
  used: number,
  elapsed: number,
  interval: number,
  goodFrames: number,
): { scale: number; goodFrames: number } {
  if (!scale || !used) return { scale, goodFrames };
  const q = (s: number) => Math.min(1, Math.max(MIN_SCALE, Math.floor(s / SCALE_STEP + 1e-9) * SCALE_STEP));
  if (elapsed > interval * 1.5) {
    const fit = q(used * Math.sqrt(interval / elapsed));
    return { scale: Math.min(scale, fit), goodFrames: 0 };
  }
  if (used === scale && scale < 1 && goodFrames + 1 >= 30) {
    return { scale: Math.min(1, scale + SCALE_STEP), goodFrames: 0 };
  }
  return { scale, goodFrames: used === scale ? goodFrames + 1 : goodFrames };
}
