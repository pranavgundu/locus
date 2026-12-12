/** Rebuilds a scene sampled by `SceneSession.sample_packed` (crates/core/src/api/packed.rs).
 *
 * The engine sends geometry runs as flat buffers plus a layout of where each run
 * lives. Each run becomes the packed record form of `transfer.ts`, a view into
 * the shared buffer, which the UI thread unpacks to the same `{x, y}` / `{x, y, z}`
 * records as the JSON route produced. Surface meshes arrive in the renderer's
 * layout already (or, with no exact normals, as positions the normals are averaged from).
 * Coordinates are f64; only the render-only surface mesh is f32, and per-vertex colors
 * (f32 in the engine) travel widened to f64. The desktop host sends the same layout in one
 * binary frame (`decodeFrame`). */

import { averageNormals } from "../surface-mesh";

const PACKED = "__locusPackedRecords";
type Range = [number, number];
type RowLayout = {
  segments?: Range[]; contours?: Range[]; points?: Range; inequality_mesh?: Range; polygon_mesh?: Range;
  connected_paths?: Range[]; styled_contours?: Range[]; space_segments?: Range[]; points3d?: Range;
  connected_paths3d?: Range[]; polygons?: Range[];
  vertex_colors?: ColorLayout;
  surface?: { positions: Range; normals?: Range; colors?: Range };
};
type ColorLayout = {
  segments: Range[]; contours: Range[]; styled_contours: Range[]; connected_paths: Range[]; space_segments: Range[];
  connected_paths3d: Range[]; polygons: Range[]; points: Range; points3d: Range; polygon_mesh: Range; inequality_mesh: Range;
};
type Graph = Record<string, unknown> & {
  connected_paths?: { points: unknown }[]; styled_contours?: { points: unknown }[]; connected_paths3d?: { points: unknown }[]; polygons?: { vertices: unknown }[];
};

export type { RowLayout };

/** Splits the desktop host's binary frame (`Packed::into_frame` in crates/core/src/api/packed.rs):
 * four little-endian u32 (JSON bytes, layout bytes, f64 count, f32 count), the JSON, the layout,
 * padding to a multiple of 8, the f64s, the f32s. The typed arrays view the buffer in place. */
export function decodeFrame(buffer: ArrayBuffer) {
  const head = new DataView(buffer);
  const jsonLength = head.getUint32(0, true), layoutLength = head.getUint32(4, true);
  const f64Length = head.getUint32(8, true), f32Length = head.getUint32(12, true);
  const text = 16 + jsonLength + layoutLength, start = text + ((8 - (text % 8)) % 8);
  if (start + f64Length * 8 + f32Length * 4 > buffer.byteLength) throw new Error("Malformed engine frame");
  const decoder = new TextDecoder();
  return {
    json: decoder.decode(new Uint8Array(buffer, 16, jsonLength)),
    layout: layoutLength ? decoder.decode(new Uint8Array(buffer, 16 + jsonLength, layoutLength)) : "",
    f64: new Float64Array(buffer, start, f64Length),
    f32: new Float32Array(buffer, start + f64Length * 8, f32Length),
  };
}

export function attachGeometry(scene: { rows: unknown[] }, layout: (RowLayout | null)[], f64: Float64Array, f32: Float32Array, transfer: Transferable[]) {
  const xy = ["x", "y"], xyz = ["x", "y", "z"];
  const run = (keys: string[], [at, length]: Range, tuple?: number) =>
    ({ [PACKED]: keys, data: f64.subarray(at, at + length), ...(tuple ? { tuple } : {}) });
  const floats = ([at, length]: Range) => f32.subarray(at, at + length);
  layout.forEach((row, i) => {
    const graph = (scene.rows[i] as { graph?: Graph | null } | undefined)?.graph;
    if (!row || !graph) return;
    if (row.segments) graph.segments = row.segments.map((r) => run(xy, r));
    if (row.contours) graph.contours = row.contours.map((r) => run(xy, r));
    if (row.points) graph.points = run(xy, row.points);
    if (row.inequality_mesh) graph.inequality_mesh = run(xy, row.inequality_mesh, 3);
    if (row.polygon_mesh) graph.polygon_mesh = run(xy, row.polygon_mesh, 3);
    row.connected_paths?.forEach((r, j) => { graph.connected_paths![j].points = run(xy, r); });
    row.styled_contours?.forEach((r, j) => { graph.styled_contours![j].points = run(xy, r); });
    if (row.space_segments) graph.space_segments = row.space_segments.map((r) => run(xyz, r));
    if (row.points3d) graph.points3d = run(xyz, row.points3d);
    row.connected_paths3d?.forEach((r, j) => { graph.connected_paths3d![j].points = run(xyz, r); });
    row.polygons?.forEach((r, j) => { graph.polygons![j].vertices = run(xy, r); });
    if (row.vertex_colors) {
      // Runs of [r, g, b] triples; an empty one is the empty array the JSON route has.
      const c = row.vertex_colors, rgb = (r: Range) => (r[1] ? run([], r, 3) : []);
      graph.vertex_colors = {
        segments: c.segments.map(rgb), contours: c.contours.map(rgb), styled_contours: c.styled_contours.map(rgb),
        connected_paths: c.connected_paths.map(rgb), points: rgb(c.points), space_segments: c.space_segments.map(rgb),
        connected_paths3d: c.connected_paths3d.map(rgb), points3d: rgb(c.points3d),
        ...(c.polygons.length ? { polygons: c.polygons.map(rgb) } : {}),
        ...(c.polygon_mesh[1] ? { polygon_mesh: rgb(c.polygon_mesh) } : {}),
        ...(c.inequality_mesh[1] ? { inequality_mesh: rgb(c.inequality_mesh) } : {}),
      };
    }
    if (row.surface) {
      delete graph.surface_triangles;
      const positions = floats(row.surface.positions);
      let normals: Float32Array;
      if (row.surface.normals) normals = floats(row.surface.normals);
      else averageNormals(positions, null, (normals = new Float32Array(positions.length)));
      graph.surface_mesh = { positions, normals, colors: row.surface.colors ? floats(row.surface.colors) : null };
    }
  });
  if (f64.length && !transfer.includes(f64.buffer)) transfer.push(f64.buffer);
  if (f32.length && !transfer.includes(f32.buffer)) transfer.push(f32.buffer);
}
