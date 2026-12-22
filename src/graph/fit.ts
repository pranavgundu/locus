import type { SceneResult } from "../engine/scene";
import type { Pt, Value } from "../lib/types";
import type { Row, View2D } from "../state/model";
import { viewValue, type LogAxes } from "./axes";

/** Points written in a row's value, in view coordinates. The drawn points are only those near the view, so they cannot say where the data is. */
function valuePoints(value: Value | null | undefined, log: LogAxes, out: Pt[]) {
  if (value?.type === "point" && Array.isArray(value.value)) {
    const [x, y] = value.value as number[];
    out.push({ x: viewValue(log.x, x), y: viewValue(log.y, y) });
  } else if (value?.type === "list" && Array.isArray(value.value)) for (const item of value.value as Value[]) valuePoints(item, log, out);
}

/** Everything Zoom fit frames: table points, plotted residuals and statistical plots; or, in a graph without
 *  those, its points and polygons. Curves run on forever, so they are not counted. */
export function fitPoints(result: SceneResult, rows: Row[], log: LogAxes): Pt[] {
  const owners = new Set(rows.flatMap((r) => r.kind === "table" ? [r.id] : r.kind === "expression" && r.regression?.residualsRow ? [r.regression.residualsRow] : []));
  const data: Pt[] = [], other: Pt[] = [];
  for (const [id, row] of result.rows) {
    const style = result.doc.styles.get(id), g = row.graph;
    if (!style || style.hidden || !g) continue;
    const plot = g.data_plot, out = owners.has(style.owner) || plot ? data : other;
    const before = out.length;
    valuePoints(row.value, log, out);
    if (out.length === before) for (const p of g.points) out.push(p);
    for (const polygon of g.polygons) for (const p of polygon.vertices) out.push(p);
    for (const path of g.connected_paths) for (const p of path.points) out.push(p);
    if (plot?.kind === "histogram") for (const bar of plot.geometry.bars) {
      out.push({ x: bar.lower, y: bar.height }, { x: bar.upper, y: bar.height });
      if (!log.y) out.push({ x: bar.lower, y: 0 });
    } else if (plot?.kind === "dot_plot") for (const s of plot.geometry.stacks) {
      const d = plot.geometry.bin_width;
      out.push({ x: s.x - d / 2, y: s.count * d }, { x: s.x + d / 2, y: log.y ? d / 2 : 0 });
    } else if (plot?.kind === "box_plot") {
      const b = plot.geometry.box_plot;
      for (const x of [b.lower_fence, b.upper_fence, b.q1, b.q3, ...b.outliers]) out.push({ x, y: b.y - b.box_height / 2 }, { x, y: b.y + b.box_height / 2 });
    }
  }
  // Points a log axis cannot show are parked far off screen (OFF_AXIS in the engine).
  const shown = (points: Pt[]) => points.filter((p) => Number.isFinite(p.x) && Number.isFinite(p.y) && (!log.x || p.x > -1e5) && (!log.y || p.y > -1e5));
  const own = shown(data);
  return own.length ? own : shown(other);
}

/** The view that frames `points` with a margin; with `square` units, the coarser of the two scales so neither axis is cropped. */
export function fitView(points: Pt[], width: number, height: number, square: boolean): View2D | null {
  if (!points.length) return null;
  const lo = { x: Infinity, y: Infinity }, hi = { x: -Infinity, y: -Infinity };
  for (const p of points) {
    lo.x = Math.min(lo.x, p.x); lo.y = Math.min(lo.y, p.y);
    hi.x = Math.max(hi.x, p.x); hi.y = Math.max(hi.y, p.y);
  }
  // A single point or a flat run of points still needs a window to land in.
  const padX = (hi.x - lo.x || Math.abs(lo.x) || 1) * 0.1, padY = (hi.y - lo.y || Math.abs(lo.y) || 1) * 0.1;
  const view = { xMin: lo.x - padX, xMax: hi.x + padX, yMin: lo.y - padY, yMax: hi.y + padY };
  if (!square || !width || !height) return view;
  const unit = Math.max((view.xMax - view.xMin) / width, (view.yMax - view.yMin) / height);
  const cx = view.xMin + (view.xMax - view.xMin) / 2, cy = view.yMin + (view.yMax - view.yMin) / 2;
  return { xMin: cx - unit * width / 2, xMax: cx + unit * width / 2, yMin: cy - unit * height / 2, yMax: cy + unit * height / 2 };
}
