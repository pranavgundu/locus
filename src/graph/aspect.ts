import { type View2D } from "../state/model";

/** Whether a zoom by `factor` to a view `width` units wide is refused: only when it moves further past a limit, so
 * a wider or narrower view (typed bounds, Zoom Fit) can still be zoomed back. */
export const zoomBlocked = (width: number, factor: number) => (width > 1e9 && factor > 1) || (width < 1e-9 && factor < 1);

/** The factor of one press of a zoom button. */
export const ZOOM_STEP = 0.7;
/** Whether one more press in (or out) would do anything. */
export const canZoom = (v: View2D, inward: boolean) => {
  const factor = inward ? ZOOM_STEP : 1 / ZOOM_STEP;
  return !zoomBlocked((v.xMax - v.xMin) * factor, factor);
};

/** Keep units square: stretch y to the canvas aspect around the current centre. */
export function fitAspect(v: View2D, width: number, height: number): View2D {
  if (!width || !height) return v;
  const cy = v.yMin + (v.yMax - v.yMin) / 2, half = (v.xMax - v.xMin) / 2 * (height / width);
  return { ...v, yMin: cy - half, yMax: cy + half };
}
