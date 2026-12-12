import type { Transform } from "./layer-types";
import type { ExpressionRow, GraphSettings } from "../state/model";

type LabelStyle = Pick<ExpressionRow, "labelSize" | "labelAnchor" | "labelAngle" | "labelNoOutline">;
export type ExportPointLabel = { x: number; y: number; text: string; row: LabelStyle };

export function pointLabelLayout(row: LabelStyle) {
  const anchor = row.labelAnchor && row.labelAnchor !== "auto" ? row.labelAnchor : "above-right";
  const left = anchor.endsWith("left"), right = anchor.endsWith("right");
  const above = anchor.startsWith("above"), below = anchor.startsWith("below");
  return {
    size: 15 * (row.labelSize ?? 1),
    x: left ? -1 : right ? 0 : -0.5, y: above ? -1 : below ? 0 : -0.5,
    dx: left ? -9 : right ? 9 : 0, dy: above ? -7.2 : below ? 7.2 : 0,
    angle: -(row.labelAngle ?? 0) * Math.PI / 180,
  };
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
