import type { GraphOutput, Pt, VertexColor } from "../lib/types";
import type { GraphStyle } from "../engine/document";
import { drawsGraph } from "../engine/document";
import type { SceneResult } from "../engine/scene";
import { DEFAULT_INEQUALITY_FILL, DEFAULT_POLYGON_FILL, type Row } from "../state/model";
import { rgb, type RGB } from "./colors";
import type { Layer } from "./types";
import { viewValue, type LogAxes } from "./axes";

/** Geometry the pointer can find: traced curves and draggable points, by owning list row. */
export type Pickable = {
  curves: { id: string; owner: string; paths: Pt[][]; periodic?: NonNullable<GraphOutput["periodic_lines"]>[number] }[];
  /** `index` is the point's position within its graph, which maps a table point back to its data row. */
  points: { id: string; owner: string; p: Pt; index: number; visibleMark: boolean }[];
  /** Shader-drawn implicit curves. Their preview contours are far too coarse to
   * pick from (whole branches can be missing), so the pointer is projected onto
   * the equation by the engine instead. */
  exact: { id: string; owner: string }[];
};

export type Built2D = { layers: Layer[]; pick: Pickable; graphs: Map<string, GraphOutput> };

const fillTris = (tris: [Pt, Pt, Pt][]) => {
  const out = new Float64Array(tris.length * 6);
  tris.forEach((t, i) => t.forEach((p, j) => { out[i * 6 + j * 2] = p.x; out[i * 6 + j * 2 + 1] = p.y; }));
  return out;
};
const rect = (x0: number, y0: number, x1: number, y1: number) =>
  new Float64Array([x0, y0, x1, y0, x1, y1, x0, y0, x1, y1, x0, y1]);

/** Fan-triangulate the region under a sampled density between `lo` and `hi`, down to `base`. */
function underCurve(paths: Pt[][], lo: number, hi: number, base: number): Float64Array {
  const out: number[] = [];
  for (const path of paths) for (let i = 1; i < path.length; i++) {
    const a = path[i - 1], b = path[i];
    const x0 = Math.max(lo, a.x), x1 = Math.min(hi, b.x);
    if (!(x1 > x0) || !Number.isFinite(a.y + b.y)) continue;
    const at = (x: number) => a.y + ((b.y - a.y) * (x - a.x)) / (b.x - a.x || 1);
    const y0 = at(x0), y1 = at(x1);
    out.push(x0, base, x1, base, x1, y1, x0, base, x1, y1, x0, y0);
  }
  return new Float64Array(out);
}

/** The shortest an arrow may be, as a share of the longest: a weak vector still shows its direction instead of collapsing to a dot. */
export const MIN_ARROW_SHARE = 0.3;
/** An arrow's stroke as a share of the row's line width (1.4 of the default 2.5). */
const ARROW_WIDTH_SHARE = 0.56;

/** Stretches arrows shorter than `MIN_ARROW_SHARE` of the longest to that length, along their own direction. A zero vector has none and stays a point. */
export function withMinimumReach<S extends { start: Pt; end: Pt }>(segments: S[]): S[] {
  const length = (s: S) => Math.hypot(s.end.x - s.start.x, s.end.y - s.start.y);
  const floor = MIN_ARROW_SHARE * segments.reduce((m, s) => Math.max(m, length(s)), 0);
  return segments.map((s) => {
    const l = length(s);
    if (!(l > 0) || l >= floor) return s;
    const k = floor / l;
    return { ...s, end: { x: s.start.x + (s.end.x - s.start.x) * k, y: s.start.y + (s.end.y - s.start.y) * k } };
  });
}

/** A curve can have more paths than a call can take arguments, so never `push(...items)`. */
const append = <T>(to: T[], items: T[]) => { for (const item of items) to.push(item); };

/** Finer stand-ins for shader-drawn graphs whose shader is still compiling, by the graph they stand in for. */
const previews = new WeakMap<GraphOutput, GraphOutput>();
export function setPreview(graph: GraphOutput, fine: GraphOutput) {
  previews.set(graph, { ...graph, contours: fine.contours.length ? fine.contours : fine.segments, styled_contours: fine.styled_contours,
    inequality_mesh: fine.inequality_mesh, inequality_mesh_colors: fine.inequality_mesh_colors });
}

type Emitted = { key: string; layers: Layer[]; curves: Pickable["curves"]; points: Pickable["points"]; exact: Pickable["exact"] };
/** A row's layers depend only on its geometry object, style, scale and window: when a
 * scene update leaves them unchanged (another row edited, a tile of another row
 * refined), the same layer objects are reused, and the renderer keeps their buffers. */
const emitted = new WeakMap<GraphOutput, Map<string, Emitted>>();

/** `scale` multiplies line widths and point sizes (projector mode). */
export function build2D(result: SceneResult, rows: Row[], scale = 1, log: LogAxes = { x: false, y: false }): Built2D {
  const layers: Layer[] = [];
  const pick: Pickable = { curves: [], points: [], exact: [] };
  const graphs = new Map<string, GraphOutput>();
  const latexOf = new Map(rows.flatMap((r) => (r.kind === "expression" ? [[r.id, r.latex] as const] : [])));
  const b = result.bounds;

  const emit = (id: string, style: GraphStyle, g: GraphOutput) => {
    const key = `${id}|${JSON.stringify(style)}|${scale}|${b.x_min},${b.x_max},${b.y_min},${b.y_max}|${g.color ?? rgb(style.color)}`;
    let byKey = emitted.get(g);
    const hit = byKey?.get(key);
    if (hit) {
      append(layers, hit.layers);
      append(pick.curves, hit.curves);
      append(pick.points, hit.points);
      append(pick.exact, hit.exact);
      return;
    }
    const start = [layers.length, pick.curves.length, pick.points.length, pick.exact.length];
    emitRow(id, style, g);
    if (!byKey) emitted.set(g, (byKey = new Map()));
    // Rows keep few variants (style or window changes); drop older ones.
    if (byKey.size >= 4) byKey.clear();
    byKey.set(key, { key, layers: layers.slice(start[0]), curves: pick.curves.slice(start[1]),
      points: pick.points.slice(start[2]), exact: pick.exact.slice(start[3]) });
  };
  const emitRow = (id: string, style: GraphStyle, g: GraphOutput) => {
    const paint = g.color ?? rgb(style.color);
    const color: RGB = [paint[0], paint[1], paint[2]], fieldAlpha = g.color?.[3] ?? 1;
    const a = style.opacity * fieldAlpha, w = style.lineWidth * scale;
    const curves: Pt[][] = [];
    // A strict inequality leaves its boundary out, so that line is never solid; dotted says the same.
    const boundary = (kind: string | null | undefined) => (kind === "dashed" && style.lineStyle !== "dotted" ? "dashed" : style.lineStyle);
    const line = (paths: Pt[][], dash: "solid" | "dashed" | "dotted" = style.lineStyle, width = w, alpha = a) => {
      if (!paths.length || style.hideLines) return;
      layers.push({ id, kind: "line", paths, color, alpha, width, dash, colored: paths.some((p) => p.some((q) => q.c)) });
      append(curves, paths);
    };
    // Triangles colored by a color field become one fill layer per color.
    const fill = (tris: [Pt, Pt, Pt][], colors: VertexColor[] | undefined, alpha: number) => {
      if (!tris.length) return;
      if (!colors?.length) { layers.push({ id, kind: "fill", triangles: fillTris(tris), color, alpha: alpha * fieldAlpha }); return; }
      const groups = new Map<string, { color: RGB; alpha: number; tris: [Pt, Pt, Pt][] }>();
      tris.forEach((t, i) => {
        const c = colors[i];
        const valid = c && c[0] >= 0;
        const shade = valid ? [c[0], c[1], c[2]].map(v => Math.round(v * 255) / 255) as RGB : color;
        const opacity = alpha * (valid ? Math.round((c[3] ?? 1) * 255) / 255 : fieldAlpha);
        const key = `${shade}/${opacity}`;
        const group = groups.get(key) ?? groups.set(key, { color: shade, alpha: opacity, tris: [] }).get(key)!;
        group.tris.push(t);
      });
      for (const group of groups.values()) layers.push({ id, kind: "fill", triangles: fillTris(group.tris), color: group.color, alpha: group.alpha });
    };
    const shader = g.implicit_shader;
    if (shader?.kind === "fill") {
      // The CPU preview mesh stands in only until the shader fill is compiled.
      const preview = style.fillOpacity ?? DEFAULT_INEQUALITY_FILL;
      const before = layers.length;
      fill(g.inequality_mesh, g.inequality_mesh_colors, preview);
      for (let i = before; i < layers.length; i++) (layers[i] as { fallbackFor?: string }).fallbackFor = id;
    } else fill(g.inequality_mesh, g.inequality_mesh_colors, style.fillOpacity ?? DEFAULT_INEQUALITY_FILL);
    fill(g.polygon_mesh, g.polygon_mesh_colors, style.fillOpacity ?? DEFAULT_POLYGON_FILL);
    if (shader?.kind === "expression" && !style.hideLines) {
      layers.push({ id, kind: "implicit", shader: shader.program, color, alpha: a, width: w,
        ...(shader.mask ? { mask: shader.mask } : {}), ...(shader.polar ? { polar: true } : {}),
        ...(g.shader_tiles?.length && !shader.polar ? { tiles: g.shader_tiles, tilesBounds: b } : {}) });
      if(g.contours.length) layers.push({id,kind:"line",paths:g.contours,color,alpha:a,width:w,dash:"solid",fallbackFor:id,colored:g.contours.some(p=>p.some(q=>q.c))});
      pick.exact.push({ id, owner: style.owner });
    } else if (shader?.kind === "fill") {
      layers.push({ id, kind: "implicit", pass: "fill", shader: shader.predicate, color, alpha: style.fillOpacity ?? DEFAULT_INEQUALITY_FILL, width: 0 });
      if (!style.hideLines) {
        // Dashed boundaries are not available on the GPU stroke pass: they are drawn solid.
        for (const b of shader.boundaries ?? []) layers.push({ id, kind: "implicit", shader: b.program, color, alpha: a, width: w, ...(b.mask ? { mask: b.mask } : {}) });
        if (g.contours.length) layers.push({ id, kind: "line", paths: g.contours, color, alpha: a, width: w, dash: boundary(g.boundary_style), fallbackFor: id });
        if (shader.boundaries?.length) pick.exact.push({ id, owner: style.owner });
      }
    }
    line(g.segments);
    const styled = g.styled_contours ?? [];
    if (styled.length) {
      const first = layers.length;
      for (const c of styled) line([c.points], boundary(c.style));
      // Coarse preview boundaries give way to the GPU strokes once those are drawn.
      if (shader?.kind === "fill" && shader.boundaries?.length) for (let i = first; i < layers.length; i++) (layers[i] as { fallbackFor?: string }).fallbackFor = id;
    }
    else if (!shader) line(g.contours, boundary(g.boundary_style));
    if (!g.point_list_join || style.connectPoints) {
      for (const p of g.connected_paths) line([p.closed && p.points.length ? [...p.points, p.points[0]] : p.points], g.point_list_join ? style.lineStyle : p.style);
    }
    g.polygons.forEach((poly, k) => {
      if (!poly.vertices.length) return;
      const shades = g.polygon_colors?.[k];
      const ring = poly.vertices.map((v, j) => (shades?.[j] && shades[j][0] >= 0 ? { ...v, c: shades[j] } : v));
      line([[...ring, ring[0]]]);
    });
    for (const fam of g.periodic_lines ?? []) {
      if (style.hideLines) break;
      const lo = fam.axis === "x" ? b.x_min : b.y_min, hi = fam.axis === "x" ? b.x_max : b.y_max;
      const first = Math.ceil((lo - fam.offset) / fam.spacing), last = Math.floor((hi - fam.offset) / fam.spacing);
      if (!(fam.spacing > 0) || !Number.isFinite(fam.spacing) || !Number.isFinite(fam.offset)) continue;
      if (last - first > 400 || !Number.isSafeInteger(first) || !Number.isSafeInteger(last)) {
        // The family is exact and global. Draw its pattern analytically;
        // enumerating it either drops dense graphs or stalls at huge indices.
        pick.curves.push({ id, owner: style.owner, paths: [], periodic: fam });
        layers.push({ id, kind: "periodic", ...fam, color, alpha: a, width: w, dash: style.lineStyle });
        continue;
      }
      const paths: Pt[][] = [];
      for (let i = 0; i <= last - first; i++) {
        const v = fam.offset + (first + i) * fam.spacing;
        paths.push(fam.axis === "x" ? [{ x: v, y: b.y_min }, { x: v, y: b.y_max }] : [{ x: b.x_min, y: v }, { x: b.x_max, y: v }]);
      }
      line(paths);
    }
    if (g.field_segments?.length) {
      // Arrows are their own thing, not curves: the row's "hide lines" and dash style do not apply, the width
      // follows the line width slider, and an arrow is never a hover or trace target.
      const max = g.field_segments.reduce((m, s) => Math.max(m, s.magnitude), 1e-12);
      const segments = withMinimumReach(g.field_segments);
      const arrowWidth = w * ARROW_WIDTH_SHARE, arrowAlpha = 0.55 * a;
      const arrow = (paths: Pt[][], alpha: number) => {
        if (paths.length) layers.push({ id, kind: "line", paths, color, alpha, width: arrowWidth, dash: "solid" });
      };
      arrow(segments.map((s) => [s.start, s.end]), arrowAlpha);
      // Arrowheads: a compact chevron of uniform size and shape on every arrow.
      const heads: Pt[][] = [];
      const spanX = b.x_max - b.x_min || 1, spanY = b.y_max - b.y_min || 1;
      const cells = Math.max(2, Math.round(Math.sqrt(segments.length)));
      const headLen = 0.3 / cells, spread = 0.4;
      for (const s of segments) {
        const dx = (s.end.x - s.start.x) / spanX, dy = (s.end.y - s.start.y) / spanY;
        const len = Math.hypot(dx, dy);
        if (!(len > 0)) continue;
        const h = Math.min(headLen, 0.45 * len), ux = dx / len, uy = dy / len;
        const back = (sign: number) => ({
          x: s.end.x - (h * (ux - sign * spread * uy)) * spanX,
          y: s.end.y - (h * (uy + sign * spread * ux)) * spanY,
        });
        heads.push([back(1), s.end, back(-1)]);
      }
      arrow(heads, arrowAlpha * Math.min(1, 0.4 + max));
    }
    const plot = g.data_plot;
    if (plot?.kind === "histogram") {
      for (const bar of plot.geometry.bars) {
        layers.push({ id, kind: "fill", triangles: rect(bar.lower, 0, bar.upper, bar.height), color, alpha: 0.22 * a });
        line([[{ x: bar.lower, y: 0 }, { x: bar.lower, y: bar.height }, { x: bar.upper, y: bar.height }, { x: bar.upper, y: 0 }]], "solid", 1.4 * scale);
      }
    } else if (plot?.kind === "dot_plot") {
      const pts: Pt[] = [];
      for (const s of plot.geometry.stacks) for (let i = 0; i < s.count; i++) pts.push({ x: s.x, y: (i + 0.5) * plot.geometry.bin_width });
      layers.push({ id, kind: "point", points: pts, color, alpha: a, size: 5, open: false });
    } else if (plot?.kind === "box_plot") {
      const bp = plot.geometry.box_plot, y0 = bp.y - bp.box_height / 2, y1 = bp.y + bp.box_height / 2;
      layers.push({ id, kind: "fill", triangles: rect(bp.q1, y0, bp.q3, y1), color, alpha: 0.12 * a });
      line([
        [{ x: bp.q1, y: y0 }, { x: bp.q3, y: y0 }, { x: bp.q3, y: y1 }, { x: bp.q1, y: y1 }, { x: bp.q1, y: y0 }],
        [{ x: bp.median, y: y0 }, { x: bp.median, y: y1 }],
        [{ x: bp.lower_fence, y: bp.y }, { x: bp.q1, y: bp.y }], [{ x: bp.q3, y: bp.y }, { x: bp.upper_fence, y: bp.y }],
        [{ x: bp.lower_fence, y: y0 + bp.box_height * 0.25 }, { x: bp.lower_fence, y: y1 - bp.box_height * 0.25 }],
        [{ x: bp.upper_fence, y: y0 + bp.box_height * 0.25 }, { x: bp.upper_fence, y: y1 - bp.box_height * 0.25 }],
      ], "solid", 1.6 * scale);
      if (bp.outliers.length) layers.push({ id, kind: "point", points: bp.outliers.map((x) => ({ x, y: bp.y })), color, alpha: a, size: 3.5, open: true });
    }
    // "Join points with lines" connects a point list in order, breaking at undefined points.
    if (style.connectPoints && !g.point_list_join && g.points.length > 1) {
      const runs: Pt[][] = [[]];
      for (const p of g.points) {
        if (Number.isFinite(p.x) && Number.isFinite(p.y)) runs[runs.length - 1].push(p);
        else if (runs[runs.length - 1].length) runs.push([]);
      }
      line(runs.filter((r) => r.length > 1));
    }
    if (g.points.length && !style.hidePoints) layers.push({
      id, kind: "point", points: g.points, color, alpha: (style.pointOpacity ?? style.opacity) * fieldAlpha, size: (style.pointSize ?? 4.5 + (style.lineWidth - 2.5) * 0.6) * scale,
      open: style.pointStyle === "open", shape: style.pointStyle, outline: style.pointOutline, colored: g.points.some((p) => p.c),
    });

    if (curves.length) pick.curves.push({ id, owner: style.owner, paths: curves });
    g.points.forEach((p, index) => pick.points.push({ id, owner: style.owner, p, index, visibleMark: !style.hidePoints }));
  };

  for (const [id, row] of result.rows) {
    const style = result.doc.styles.get(id);
    if (!style || !row.graph) continue;
    const latex = latexOf.get(id);
    if (latex !== undefined && !drawsGraph(latex, row.value?.type)) continue;
    graphs.set(id, row.graph);
    if (style.hidden) continue;
    emit(id, style, previews.get(row.graph) ?? row.graph);
  }
  for (const s of result.doc.shades) {
    const g = result.rows.get(s.pdf)?.graph;
    const style = result.doc.styles.get(s.pdf);
    const owner = result.doc.styles.get(s.owner);
    if (!g || !style || style.hidden || owner?.hidden) continue;
    // The bounds are values and the curve is in view coordinates; a bound a log axis cannot show is off its left
    // edge. A log y axis has no zero to stand on, so the shading reaches the bottom of the window.
    const at = (v: number) => (log.x && !(v > 0) ? -Infinity : viewValue(log.x, v));
    layers.unshift({ id: s.owner, kind: "fill", triangles: underCurve(g.segments, at(s.lo), at(s.hi), log.y ? b.y_min : 0), color: rgb(s.color), alpha: 0.2 * (owner?.opacity ?? 1) });
  }
  return { layers, pick, graphs };
}
