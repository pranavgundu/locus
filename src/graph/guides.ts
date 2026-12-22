import type { Transform } from "./types";
import type { ExpressionRow, GraphSettings } from "../state/model";

type LabelStyle = Pick<ExpressionRow, "labelSize" | "labelAnchor" | "labelAngle" | "labelNoOutline">;
export type ExportPointLabel = { x: number; y: number; text: string; row: LabelStyle };

/** Where a point's label goes. An automatic label stands above and to the right, or on the other side where the
 *  edge of the graph would cut it off: `at` gives the point, the graph's size and the label's width, in pixels. */
export function pointLabelLayout(row: LabelStyle, at?: { x: number; y: number; width: number; height: number; text: number }) {
  let anchor: string = row.labelAnchor && row.labelAnchor !== "auto" ? row.labelAnchor : "above-right";
  if (at && anchor === "above-right" && row.labelAnchor !== "above-right" && !row.labelAngle && at.x >= 0 && at.x <= at.width && at.y >= 0 && at.y <= at.height) {
    const tall = 15 * (row.labelSize ?? 1) * 1.2 + 7.2, wide = at.text + 9;
    anchor = `${at.y < tall && at.y + tall <= at.height ? "below" : "above"}-${at.x + wide > at.width && at.x >= wide ? "left" : "right"}`;
  }
  const left = anchor.endsWith("left"), right = anchor.endsWith("right");
  const above = anchor.startsWith("above"), below = anchor.startsWith("below");
  return {
    size: 15 * (row.labelSize ?? 1),
    x: left ? -1 : right ? 0 : -0.5, y: above ? -1 : below ? 0 : -0.5,
    dx: left ? -9 : right ? 9 : 0, dy: above ? -7.2 : below ? 7.2 : 0,
    angle: -(row.labelAngle ?? 0) * Math.PI / 180,
  };
}

type Box = { x: number; y: number; w: number; h: number };
/** The corner of a coordinate label `text` px wide for a dot at `s`: above and to the right, moved to the other
 *  side where the graph's edge or the zoom buttons (`avoid`) would hide it. `lift` clears a finger. */
export function traceLabelPlace(s: { x: number; y: number }, text: number, width: number, height: number, options: { lift?: boolean; below?: boolean; avoid?: Box | null } = {}) {
  const tall = 22, above = s.y - (options.lift ? 60 : 26), under = s.y + 8;
  const top = (options.below ? under + tall <= height : above < 2) ? under : above;
  const fits = (left: number) => left >= 4 && left + text <= width - 4
    && !(options.avoid && left + text > options.avoid.x - 4 && left < options.avoid.x + options.avoid.w && top < options.avoid.y + options.avoid.h && top + tall > options.avoid.y);
  const left = [s.x + 10, s.x - 10 - text].find(fits) ?? Math.max(4, Math.min(s.x + 10, width - text - 4));
  return { left, top };
}

/** Screen-space guide geometry shared by the canvas and SVG. */
export function polarGuides(t: Transform, origin: { x: number; y: number }, major: number, minor: number, showMinor: boolean) {
  const { width, height, sx, sy } = t;
  const { x, y } = origin;
  const nx = Math.min(Math.max(x, 0), width) - x, ny = Math.min(Math.max(y, 0), height) - y;
  const minRadius = Math.hypot(nx / sx, ny / sy);
  const maxRadius = Math.hypot(Math.max(Math.abs(x), Math.abs(width - x)) / sx,
    Math.max(Math.abs(y), Math.abs(height - y)) / sy);
  const reach = Math.hypot(width, height) + Math.hypot(x, y);
  const layer = (step: number, degrees: number, minor: boolean) => {
    const first = Math.max(1, Math.ceil(minRadius / step)), last = Math.floor(maxRadius / step);
    const count = last - first + 1;
    const radii = step > 0 && count > 0 && count <= 2001 ? Array.from({ length: count }, (_, i) => (first + i) * step) : [];
    const rays: [number, number, number, number][] = [];
    if (degrees > 0 && Number.isFinite(reach)) for (let a = 0; a < 360; a += degrees) {
      if (minor && a % 15 === 0) continue;
      const theta = a * Math.PI / 180;
      const dx = sx * Math.cos(theta), dy = -sy * Math.sin(theta), length = Math.hypot(dx, dy);
      if (!(length > 0) || !Number.isFinite(length)) continue;
      const start = Math.min(major * length, reach);
      rays.push([x + dx / length * start, y + dy / length * start, x + dx / length * reach, y + dy / length * reach]);
    }
    return { radii, rays, minor };
  };
  const majorLayer = layer(major, 15, false);
  return showMinor ? [layer(minor, major * Math.min(sx, sy) > 120 ? 5 : 0, true), majorLayer] : [majorLayer];
}

export function quadrantClip(t: Pick<Transform, "width" | "height">, origin: { x: number; y: number }) {
  const x = Math.max(0, Math.min(t.width, origin.x - 2));
  return { x, width: t.width - x, height: Math.max(0, Math.min(t.height, origin.y + 2)) };
}

/** The 2D axis arrow tips and their outward directions in screen coordinates. */
export function axisArrows(settings: GraphSettings, width: number, height: number, ax: number, ay: number, showX: boolean, showY: boolean) {
  const arrows: [number, number, number, number][] = [];
  if (!settings.arrows) return arrows;
  const xMode = settings.xAxisArrowMode ?? "POSITIVE", yMode = settings.yAxisArrowMode ?? "POSITIVE";
  if (showX && (xMode === "POSITIVE" || xMode === "BOTH")) arrows.push([width - 1, ax, 1, 0]);
  if (showX && (xMode === "NEGATIVE" || xMode === "BOTH")) arrows.push([1, ax, -1, 0]);
  if (showY && (yMode === "POSITIVE" || yMode === "BOTH")) arrows.push([ay, 1, 0, -1]);
  if (showY && (yMode === "NEGATIVE" || yMode === "BOTH")) arrows.push([ay, height - 1, 0, 1]);
  return arrows;
}
