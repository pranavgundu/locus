import { RowMemo } from "./memo";
import { DEFAULT_INEQUALITY_FILL } from "../state/model";
import { rgb } from "./colors";
import { type Curve3, type Points3, type Surface } from "./renderers/3d";
import { surfaceContours } from "./contours";
import type { SceneResult } from "../engine/scene";
import type { SurfaceMesh } from "../engine/mesh";
import type { GraphOutput, Triangle, VertexColor } from "../lib/types";

export type RowGeometry = { surfaces: Surface[]; curves: Curve3[]; points: Points3[] };

/** 2D triangles laid on the plane z = 0, facing up. `colors` holds one color per triangle
 *  from a color field; a negative red channel leaves that triangle the row's color. */
function floorMesh(tris: Triangle[], colors?: VertexColor[]): SurfaceMesh {
  const positions = new Float32Array(tris.length * 9), normals = new Float32Array(tris.length * 9);
  const painted = colors?.length ? new Float32Array(tris.length * 9).fill(-1) : null;
  tris.forEach((t, i) => t.forEach((p, j) => {
    const k = i * 9 + j * 3;
    positions[k] = p.x; positions[k + 1] = p.y;
    normals[k + 2] = 1;
    const c = colors?.[i];
    if (painted && c && c[0] >= 0) painted.set(c, k);
  }));
  return { positions, normals, colors: painted };
}

/** One row's drawable geometry, in world units. */
/** Contour lines depend only on the mesh and the level count; keep them while the mesh lives. */
const contourCache = new WeakMap<object, Map<string, ReturnType<typeof surfaceContours>>>();
function contoursOf(mesh: object & Parameters<typeof surfaceContours>[0], count: number, axis?: "x" | "y") {
  let byKey = contourCache.get(mesh);
  if (!byKey) contourCache.set(mesh, (byKey = new Map()));
  const key = `${axis ?? "z"}:${count}`;
  let lines = byKey.get(key);
  if (!lines) byKey.set(key, (lines = surfaceContours(mesh, count, axis)));
  return lines;
}

/** Geometry per row, reused while the row's GraphOutput and style are unchanged (the scene cache hands back identical objects for unchanged rows). */
const geometryMemo = new RowMemo<RowGeometry | null>();
export function invalidateGeometry() { geometryMemo.invalidate(); }

export function rowGeometry(id: string, result: SceneResult): RowGeometry | null {
  const g = result.rows.get(id)?.graph, style = result.doc.styles.get(id);
  if (!style || style.hidden || !g) return null;
  return geometryMemo.get(g, style, () => buildRowGeometry(id, g, style));
}
function buildRowGeometry(id: string, g: GraphOutput, style: NonNullable<ReturnType<SceneResult["doc"]["styles"]["get"]>>): RowGeometry | null {
  const surfaces: Surface[] = [], curves: Curve3[] = [], points: Points3[] = [];
  const color = (g.color ?? rgb(style.color)) as ReturnType<typeof rgb>;
  const mesh = g.surface_mesh;
  // A row's opacity applies to its surface. The renderer draws a surface with opacity under 1 after the
  // solid ones, far to near, showing only its nearest layer (blending its own faces in mesh order
  // would stripe it).
  if (mesh) surfaces.push({ id, mesh, color, alpha: style.opacity ?? 1 });
  // Darkened ink so the lines read against the lit surface.
  const ink = color.map((v) => v * 0.45) as typeof color;
  if (mesh && style.contours) {
    const lines = contoursOf(mesh, style.contours);
    if (lines.length) curves.push({ id: `${id}#contours`, paths: lines, color: ink, alpha: 1, width: 1.5 });
  }
  if (mesh && style.verticalContours) {
    const lines = [...contoursOf(mesh, style.verticalContours, "x"), ...contoursOf(mesh, style.verticalContours, "y")];
    if (lines.length) curves.push({ id: `${id}#vertical`, paths: lines, color: ink, alpha: 1, width: 1.5 });
  }
  const paths = [...(g.space_segments ?? []), ...(g.connected_paths3d ?? []).map((p) => p.points)];
  if (paths.length && !style.hideLines) curves.push({ id, paths, color, alpha: style.opacity, width: style.lineWidth });
  // Plain 2D curves (y = f(x)) lie on the floor plane z = 0, and so does the shading of a
  // 2D inequality, at the opacity it has in 2D.
  const flat = [...g.segments, ...g.contours].map((p) => p.map((q) => ({ x: q.x, y: q.y, z: 0, c: q.c })));
  if (flat.length && !mesh) curves.push({ id, paths: flat, color, alpha: style.opacity, width: style.lineWidth });
  if (g.inequality_mesh.length && !mesh) surfaces.push({
    id: `${id}#fill`, mesh: floorMesh(g.inequality_mesh, g.inequality_mesh_colors), color, alpha: style.fillOpacity ?? DEFAULT_INEQUALITY_FILL, flat: true,
  });
  const pts = [...(g.points3d ?? []), ...g.points.map((p) => ({ x: p.x, y: p.y, z: 0, c: p.c }))];
  // "Join points with lines" connects a point list in order, breaking at undefined points.
  if (style.connectPoints && pts.length > 1) {
    const runs: typeof pts[] = [[]];
    for (const p of pts) {
      if (Number.isFinite(p.x) && Number.isFinite(p.y) && Number.isFinite(p.z)) runs[runs.length - 1].push(p);
      else if (runs[runs.length - 1].length) runs.push([]);
    }
    const joined = runs.filter((r) => r.length > 1);
    if (joined.length) curves.push({ id: `${id}#joined`, paths: joined, color, alpha: style.opacity, width: style.lineWidth });
  }
  if (pts.length && !style.hidePoints) points.push({
    id, points: pts, color, alpha: style.opacity, shape: style.pointStyle, outline: style.pointOutline, size: style.pointSize ?? 5,
  });
  return surfaces.length || curves.length || points.length ? { surfaces, curves, points } : null;
}
