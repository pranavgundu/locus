import { polarGuides } from "./guides";
import type { Transform } from "./types";

/** Circles about the origin at the grid step and rays every 15° (every 5° on minor lines
 *  when circles are far apart), as ellipses when the axes are scaled differently. */
export function drawPolarGrid(ctx: CanvasRenderingContext2D, t: Transform, o: { x: number; y: number }, major: number, minor: number, showMinor: boolean, ink: string, faint: string, scale: number) {
  for (const group of polarGuides(t, o, major, minor, showMinor)) {
    ctx.beginPath();
    ctx.strokeStyle = group.minor ? faint : ink;
    ctx.lineWidth = scale;
    for (const r of group.radii) {
      ctx.moveTo(o.x + r * t.sx, o.y);
      ctx.ellipse(o.x, o.y, r * t.sx, r * t.sy, 0, 0, Math.PI * 2);
    }
    for (const [x, y, endX, endY] of group.rays) {
      ctx.moveTo(x, y);
      ctx.lineTo(endX, endY);
    }
    ctx.stroke();
  }
}
