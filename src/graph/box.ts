/** Per-axis bounds of the 3D view. Today the view is one range centered on the origin (`cubeHalf`
 *  in engine/scene.ts); this is the representation for separate x, y and z bounds. The engine
 *  already samples such a box (x and y as the viewport, z as `z_min`/`z_max` in the sampling
 *  options); the 3D renderer, guides and clipping still assume the cube (see docs/parity.md). */
export type Box3 = { xMin: number; xMax: number; yMin: number; yMax: number; zMin: number; zMax: number };

const spans = (b: Box3) => [b.xMax - b.xMin, b.yMax - b.yMin, b.zMax - b.zMin] as const;

/** The cube the view shows today: `half` either side of the origin on every axis. */
export const cubeBox = (half: number): Box3 => ({ xMin: -half, xMax: half, yMin: -half, yMax: half, zMin: -half, zMax: half });

export const isCube = (b: Box3) => b.xMin === -b.xMax && b.yMin === -b.yMax && b.zMin === -b.zMax && b.xMax === b.yMax && b.yMax === b.zMax;

/** Finite, increasing on every axis, and with a span the engine can sample. */
export const validBox = (b: Box3) => Object.values(b).every(Number.isFinite) && spans(b).every(s => s > 0 && Number.isFinite(s));

/** Zoom Square: every axis gets the longest span, keeping each center, so one unit looks the same along x, y and z. */
export function zoomSquare(b: Box3): Box3 {
  const side = Math.max(...spans(b)), mid = (lo: number, hi: number) => (lo + hi) / 2;
  const axis = (lo: number, hi: number) => [mid(lo, hi) - side / 2, mid(lo, hi) + side / 2] as const;
  const [xMin, xMax] = axis(b.xMin, b.xMax), [yMin, yMax] = axis(b.yMin, b.yMax), [zMin, zMax] = axis(b.zMin, b.zMax);
  return { xMin, xMax, yMin, yMax, zMin, zMax };
}

/** Center Origin: keep every span and move each center to zero. */
export function centerOrigin(b: Box3): Box3 {
  const [sx, sy, sz] = spans(b);
  return { xMin: -sx / 2, xMax: sx / 2, yMin: -sy / 2, yMax: sy / 2, zMin: -sz / 2, zMax: sz / 2 };
}

/** The engine request for a box: the viewport carries x and y, the sampling options z. */
export const boxRequest = (b: Box3) => ({
  bounds: { x_min: b.xMin, x_max: b.xMax, y_min: b.yMin, y_max: b.yMax },
  options: { z_min: b.zMin, z_max: b.zMax },
});
