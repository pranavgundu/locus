/**
 * Reprojecting the previous frame while new geometry is still being sampled.
 *
 * After a pan or zoom the uploaded geometry covers only the window it was sampled for, so the
 * view shows blank edges until the next scene arrives. The renderer keeps a copy of its last
 * fully covered frame and, only for the blank strips, draws that copy moved and scaled to the
 * new view. Everything here is pure; the renderer owns the texture.
 *
 * Screen coordinates are CSS pixels with y down. A frame is described by the centre (world
 * units) and pixels per unit of its view.
 */

export type ViewFrame = { cx: number; cy: number; sx: number; sy: number; width: number; height: number; dpr: number };
export type WorldBounds = { x_min: number; x_max: number; y_min: number; y_max: number };
export type PixelRect = { x0: number; y0: number; x1: number; y1: number };

export type Reprojection =
  | { needed: false }
  | {
      needed: true;
      /** Old screen position = new screen position * scale + offset, per axis (CSS px). */
      scale: { x: number; y: number };
      offset: { x: number; y: number };
      /** The parts of the new view the uploaded geometry does not cover; the only pixels to fill. */
      gaps: PixelRect[];
    };

/** Largest zoom ratio (either direction) a stale frame is stretched by; beyond it the blur is worse than blank. */
export const MAX_REPROJECT_RATIO = 2;
/** Coverage slack in CSS pixels, so sub-pixel misses do not trigger reprojection. */
const COVER_EPS = 1;

const NO: Reprojection = { needed: false };

export function reprojection(
  oldView: ViewFrame | null,
  newView: ViewFrame,
  uploaded: WorldBounds | null,
  pending: boolean,
): Reprojection {
  // Never when the live draw is already exact, or when there is nothing to compare with.
  if (!pending || !oldView || !uploaded) return NO;
  // A resize or density change invalidates the stored pixels.
  if (oldView.width !== newView.width || oldView.height !== newView.height || oldView.dpr !== newView.dpr) return NO;
  const { width: W, height: H } = newView;
  const nums = [oldView.cx, oldView.cy, oldView.sx, oldView.sy, newView.cx, newView.cy, newView.sx, newView.sy, W, H];
  if (nums.some((v) => !Number.isFinite(v)) || !(W > 0 && H > 0)) return NO;
  if (!(oldView.sx > 0 && oldView.sy > 0 && newView.sx > 0 && newView.sy > 0)) return NO;
  const kx = oldView.sx / newView.sx, ky = oldView.sy / newView.sy;
  if (kx > MAX_REPROJECT_RATIO || kx < 1 / MAX_REPROJECT_RATIO || ky > MAX_REPROJECT_RATIO || ky < 1 / MAX_REPROJECT_RATIO) return NO;
  const bx = W / 2 + (newView.cx - oldView.cx) * oldView.sx - (W / 2) * kx;
  const by = H / 2 - (newView.cy - oldView.cy) * oldView.sy - (H / 2) * ky;

  // Uploaded window in new screen pixels.
  const ux0 = W / 2 + (uploaded.x_min - newView.cx) * newView.sx, ux1 = W / 2 + (uploaded.x_max - newView.cx) * newView.sx;
  const uy0 = H / 2 - (uploaded.y_max - newView.cy) * newView.sy, uy1 = H / 2 - (uploaded.y_min - newView.cy) * newView.sy;
  if (![ux0, ux1, uy0, uy1].every(Number.isFinite)) return NO;
  const cx0 = Math.min(W, Math.max(0, ux0)), cx1 = Math.min(W, Math.max(0, ux1));
  const cy0 = Math.min(H, Math.max(0, uy0)), cy1 = Math.min(H, Math.max(0, uy1));
  const covered = cx1 > cx0 && cy1 > cy0;
  const gaps: PixelRect[] = [];
  const add = (x0: number, y0: number, x1: number, y1: number) => {
    if (x1 - x0 > COVER_EPS && y1 - y0 > COVER_EPS) gaps.push({ x0, y0, x1, y1 });
  };
  if (!covered) add(0, 0, W, H);
  else {
    add(0, 0, W, cy0);
    add(0, cy1, W, H);
    add(0, cy0, cx0, cy1);
    add(cx1, cy0, W, cy1);
  }
  if (!gaps.length) return NO;
  // Some of the stored frame must land inside a gap, or the blit draws nothing.
  const sx0 = (0 - bx) / kx, sx1 = (W - bx) / kx, sy0 = (0 - by) / ky, sy1 = (H - by) / ky;
  const hits = gaps.some((g) => Math.min(g.x1, sx1) > Math.max(g.x0, sx0) && Math.min(g.y1, sy1) > Math.max(g.y0, sy0));
  if (!hits) return NO;
  return { needed: true, scale: { x: kx, y: ky }, offset: { x: bx, y: by }, gaps };
}

/** True when the uploaded window covers the whole view (within a pixel): the frame is exact. */
export function covers(view: ViewFrame, uploaded: WorldBounds | null): boolean {
  if (!uploaded) return false;
  const { width: W, height: H } = view;
  const x0 = W / 2 + (uploaded.x_min - view.cx) * view.sx, x1 = W / 2 + (uploaded.x_max - view.cx) * view.sx;
  const y0 = H / 2 - (uploaded.y_max - view.cy) * view.sy, y1 = H / 2 - (uploaded.y_min - view.cy) * view.sy;
  return x0 <= COVER_EPS && y0 <= COVER_EPS && x1 >= W - COVER_EPS && y1 >= H - COVER_EPS;
}
