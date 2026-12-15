import { type View2D } from "../state/model";

/** Keep units square: stretch y to the canvas aspect around the current centre. */
export function fitAspect(v: View2D, width: number, height: number): View2D {
  if (!width || !height) return v;
  const cy = v.yMin + (v.yMax - v.yMin) / 2, half = (v.xMax - v.xMin) / 2 * (height / width);
  return { ...v, yMin: cy - half, yMax: cy + half };
}
