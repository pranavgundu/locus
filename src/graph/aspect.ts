import { type View2D } from "../state/model";

/** Whether a zoom by `factor` to a view `width` units wide is refused: only when it moves further past a limit, so
 * a wider or narrower view (typed bounds, Zoom Fit) can still be zoomed back. */
export const zoomBlocked = (width: number, factor: number) => (width > 1e9 && factor > 1) || (width < 1e-9 && factor < 1);

/** Keep units square: stretch y to the canvas aspect around the current centre. */
export function fitAspect(v: View2D, width: number, height: number): View2D {
  if (!width || !height) return v;
  const cy = v.yMin + (v.yMax - v.yMin) / 2, half = (v.xMax - v.xMin) / 2 * (height / width);
  return { ...v, yMin: cy - half, yMax: cy + half };
}
