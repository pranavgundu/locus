import type { GraphOutput, Pt, Pt3, VertexColor } from "../lib/types";

/** Copies a row's per-vertex colors onto its points as `c`, so they survive clipping,
 * simplification and tile merging, which all move whole points. A vertex the color
 * field did not cover (`r < 0`) gets none and is drawn in the row's own color. */
export function paintVertices(graph: GraphOutput | null | undefined) {
  const colors = graph?.vertex_colors;
  if (!graph || !colors) return;
  const give = (p: Pt | Pt3, c: VertexColor | undefined) => { if (c && c[0] >= 0) p.c = c; };
  const paths = (list: (Pt | Pt3)[][] | undefined, found: VertexColor[][] | undefined) =>
    list?.forEach((path, i) => path.forEach((p, j) => give(p, found?.[i]?.[j])));
  // The parallel arrays are spent once their colors sit on the points.
  graph.vertex_colors = undefined;
  paths(graph.segments, colors.segments);
  paths(graph.contours, colors.contours);
  paths(graph.styled_contours?.map((c) => c.points), colors.styled_contours);
  paths(graph.connected_paths?.map((c) => c.points), colors.connected_paths);
  paths(graph.space_segments, colors.space_segments);
  paths(graph.connected_paths3d?.map((c) => c.points), colors.connected_paths3d);
  graph.points?.forEach((p, i) => give(p, colors.points?.[i]));
  graph.points3d?.forEach((p, i) => give(p, colors.points3d?.[i]));
  if (colors.polygons?.length) graph.polygon_colors = colors.polygons;
  if (colors.polygon_mesh?.length) graph.polygon_mesh_colors = colors.polygon_mesh;
  if (colors.inequality_mesh?.length) graph.inequality_mesh_colors = colors.inequality_mesh;
}

export const mixColor = (a: VertexColor, b: VertexColor, t: number): VertexColor =>
  [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t,
    (a[3] ?? 1) + ((b[3] ?? 1) - (a[3] ?? 1)) * t];
