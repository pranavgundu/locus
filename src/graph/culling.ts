import type { ImplicitLayer } from "./types";

type View = { cx: number; cy: number; sx: number; sy: number };
export type Rect = [number, number, number, number];

/** `?notiles` draws every layer over the whole view, to compare pictures with and without culling. */
const disabled = typeof location !== "undefined" && /[?&]notiles\b/.test(location.search);

/**
 * Disjoint scissor rectangles (x, y, w, h in framebuffer pixels, GL rows from the bottom) that cover everything
 * an implicit stroke layer can draw, or null when the whole framebuffer must be drawn: the layer
 * carries no tiles, or the framebuffer shows ground the tiles were not computed for.
 * `scale` is device pixels per unit at the framebuffer's resolution (sx * dpr * detail).
 */
export function tileScissors(layer: ImplicitLayer, v: View, dprDetail: number, fw: number, fh: number, clip?: Rect): Rect[] | null {
  const tiles = layer.tiles, known = layer.tilesBounds;
  if (disabled || !tiles || !known) return null;
  const kx = v.sx * dprDetail, ky = v.sy * dprDetail;
  if (!(Math.abs(kx) > 0) || !(Math.abs(ky) > 0) || !Number.isFinite(kx + ky + v.cx + v.cy)) return null;
  // The framebuffer's own extent in the world, to be inside what the tiles describe.
  const halfX = fw / 2 / Math.abs(kx), halfY = fh / 2 / Math.abs(ky);
  const slackX = halfX * 1e-6, slackY = halfY * 1e-6;
  if (v.cx - halfX < known.x_min - slackX || v.cx + halfX > known.x_max + slackX
    || v.cy - halfY < known.y_min - slackY || v.cy + halfY > known.y_max + slackY) return null;
  const [cx0, cy0, cx1, cy1] = clip ? [clip[0], clip[1], clip[0] + clip[2], clip[1] + clip[3]] : [0, 0, fw, fh];
  const out: Rect[] = [];
  for (const [x0, x1, y0, y1] of tiles) {
    const ax = (x0 - v.cx) * kx + fw / 2, bx = (x1 - v.cx) * kx + fw / 2;
    const ay = (y0 - v.cy) * ky + fh / 2, by = (y1 - v.cy) * ky + fh / 2;
    // One rounding for every edge keeps rectangles that share a world edge from overlapping by a pixel:
    // a stroke's antialiased edge drawn twice would blend twice. The engine's tiles already include a
    // margin of whole cells around the curve, so no padding is needed.
    const left = Math.max(cx0, Math.round(Math.min(ax, bx))), right = Math.min(cx1, Math.round(Math.max(ax, bx)));
    const bottom = Math.max(cy0, Math.round(Math.min(ay, by))), top = Math.min(cy1, Math.round(Math.max(ay, by)));
    if (right > left && top > bottom && x1 >= x0 && y1 >= y0 && !(x1 === x0 && y1 === y0)) out.push([left, bottom, right - left, top - bottom]);
  }
  return out;
}
