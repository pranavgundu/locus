import { RowMemo } from "./memo";
import { DEFAULT_INEQUALITY_FILL, DEFAULT_POLYGON_FILL } from "../state/model";
import { rgb } from "./colors";
import { type Curve3, type Points3, type Surface } from "./renderers/3d";
import { surfaceContours } from "./contours";
import { build2D } from "./layers";
import { resultHalf, type SceneResult } from "../engine/scene";
import type { SurfaceMesh } from "../engine/mesh";
import type { GraphOutput, Pt, Triangle, VertexColor } from "../lib/types";

export type RowGeometry = { surfaces: Surface[]; curves: Curve3[]; points: Points3[] };

/** 2D triangles laid on the plane z = 0, facing up. `colors` holds one color per triangle
 *  from a color field; a negative red channel leaves that triangle the row's color. */
function floorMesh(tris: Triangle[], colors?: VertexColor[]): SurfaceMesh {
  const positions = new Float32Array(tris.length * 9), normals = new Float32Array(tris.length * 9);
  const painted = colors?.length ? new Float32Array(tris.length * 12).fill(-1) : null;
  tris.forEach((t, i) => t.forEach((p, j) => {
    const k = i * 9 + j * 3;
    positions[k] = p.x; positions[k + 1] = p.y;
    normals[k + 2] = 1;
    const c = colors?.[i];
    if (painted && c && c[0] >= 0) painted.set([c[0], c[1], c[2], c[3] ?? 1], (i * 3 + j) * 4);
  }));
  return { positions, normals, colors: painted };
}

const unpack = (t: ArrayLike<number>): Triangle[] => Array.from({ length: t.length / 6 }, (_, i) =>
  [0, 2, 4].map((k) => ({ x: t[i * 6 + k], y: t[i * 6 + k + 1] })) as Triangle);

/** Contour lines depend only on the mesh, the level count and the box; keep them while the mesh lives. */
const contourCache = new WeakMap<object, Map<string, ReturnType<typeof surfaceContours>>>();
function contoursOf(mesh: object & Parameters<typeof surfaceContours>[0], count: number, half: number, axis?: "x" | "y") {
  let byKey = contourCache.get(mesh);
  if (!byKey) contourCache.set(mesh, (byKey = new Map()));
  const key = `${axis ?? "z"}:${count}:${half}`;
  let lines = byKey.get(key);
  if (!lines) byKey.set(key, (lines = surfaceContours(mesh, count, axis, half)));
  return lines;
}

/** What the 2D view draws for a row besides its points and shading (curves, polygon outlines, arrows,
 *  statistics plots), so the floor of the box shows the same picture. Its contours stand in for a shader. */
function floorLayers(id: string, g: GraphOutput, style: Style, result: SceneResult) {
  const drawn: GraphOutput = { ...g, points: [], inequality_mesh: [], polygon_mesh: [], implicit_shader: null };
  return build2D({
    ...result, rows: new Map([[id, { ...result.rows.get(id)!, graph: drawn }]]),
    doc: { ...result.doc, styles: new Map(result.doc.styles).set(id, { ...style, opacity: style.opacity ?? 1 }), shades: shadesOf(id, result) },
  }, []).layers;
}
const shadesOf = (id: string, result: SceneResult) => (result.doc.shades ?? []).filter((s) => s.pdf === id);
const onFloor = (path: Pt[]) => path.map((q) => ({ x: q.x, y: q.y, z: 0, c: q.c }));

/** Geometry per row, reused while the row's GraphOutput and style are unchanged (the scene cache hands back identical objects for unchanged rows). */
const geometryMemo = new RowMemo<RowGeometry | null>();
export function invalidateGeometry() { geometryMemo.invalidate(); }

type Style = NonNullable<ReturnType<SceneResult["doc"]["styles"]["get"]>>;

/** One row's drawable geometry, in world units. */
export function rowGeometry(id: string, result: SceneResult): RowGeometry | null {
  const g = result.rows.get(id)?.graph, style = result.doc.styles.get(id);
  if (!style || style.hidden || !g) return null;
  // Contour levels, arrowheads and shaded areas also depend on the box and on other rows.
  const half = resultHalf(result.bounds), shades = shadesOf(id, result);
  const key = { ...style, when: undefined, half, shades: shades.length ? JSON.stringify(shades.map((s) => [s, result.doc.styles.get(s.owner)])) : "" };
  return geometryMemo.get(g, key, () => buildRowGeometry(id, g, style, half, result));
}
function buildRowGeometry(id: string, g: GraphOutput, style: Style, half: number, result: SceneResult): RowGeometry | null {
  const surfaces: Surface[] = [], curves: Curve3[] = [], points: Points3[] = [];
  const paint = g.color ?? rgb(style.color);
  const color: ReturnType<typeof rgb> = [paint[0], paint[1], paint[2]];
  const opacity = style.opacity ?? 1, fieldAlpha = g.color?.[3] ?? 1, alpha = opacity * fieldAlpha;
  const mesh = g.surface_mesh;
  if (mesh) surfaces.push({ id, mesh, color, alpha });
  // Darkened ink so the lines read against the lit surface.
  const ink = color.map((v) => v * 0.45) as typeof color;
  if (mesh && style.contours) {
    const lines = contoursOf(mesh, style.contours, half);
    if (lines.length) curves.push({ id: `${id}#contours`, paths: lines, color: ink, alpha: fieldAlpha, width: 1.5 });
  }
  if (mesh && style.verticalContours) {
    const lines = [...contoursOf(mesh, style.verticalContours, half, "x"), ...contoursOf(mesh, style.verticalContours, half, "y")];
    if (lines.length) curves.push({ id: `${id}#vertical`, paths: lines, color: ink, alpha: fieldAlpha, width: 1.5 });
  }
  // A list of points carries the line that would join it; it is drawn only when asked for.
  const joinable = !g.point_list_join || !!style.connectPoints;
  const paths = [...(g.space_segments ?? []),
    ...(joinable ? g.connected_paths3d ?? [] : []).map((p) => (p.closed && p.points.length ? [...p.points, p.points[0]] : p.points))];
  if (paths.length && !style.hideLines) curves.push({ id, paths, color, alpha, width: style.lineWidth });
  // Everything a plain 2D row draws (curves, polygons, arrows, plots) lies on the floor plane z = 0,
  // with the colors, widths and shading it has in 2D.
  if (!mesh) {
    const shade = (tris: Triangle[], colors: VertexColor[] | undefined, opacity: number, part: string) => {
      if (tris.length) surfaces.push({ id: `${id}#${part}`, mesh: floorMesh(tris, colors), color, alpha: opacity * fieldAlpha, flat: true });
    };
    shade(g.inequality_mesh, g.inequality_mesh_colors, style.fillOpacity ?? DEFAULT_INEQUALITY_FILL, "fill");
    shade(g.polygon_mesh, g.polygon_mesh_colors, style.fillOpacity ?? DEFAULT_POLYGON_FILL, "polygon");
    for (const layer of floorLayers(id, g, style, result)) {
      if (layer.kind === "line") curves.push({ id, paths: layer.paths.map(onFloor), color: layer.color, alpha: layer.alpha, width: layer.width });
      else if (layer.kind === "fill") surfaces.push({ id: `${layer.id}#area`, mesh: floorMesh(unpack(layer.triangles)), color: layer.color, alpha: layer.alpha, flat: true });
      else if (layer.kind === "point") points.push({ id, points: onFloor(layer.points), color: layer.color, alpha: layer.alpha, size: layer.size, shape: layer.open ? "open" : layer.shape });
    }
  }
  const pts = [...(g.points3d ?? []), ...g.points.map((p) => ({ x: p.x, y: p.y, z: 0, c: p.c }))];
  // "Join points with lines" connects a point list in order, breaking at undefined points.
  if (style.connectPoints && !g.point_list_join && pts.length > 1) {
    const runs: typeof pts[] = [[]];
    for (const p of pts) {
      if (Number.isFinite(p.x) && Number.isFinite(p.y) && Number.isFinite(p.z)) runs[runs.length - 1].push(p);
      else if (runs[runs.length - 1].length) runs.push([]);
    }
    const joined = runs.filter((r) => r.length > 1);
    if (joined.length && !style.hideLines) curves.push({ id: `${id}#joined`, paths: joined, color, alpha, width: style.lineWidth });
  }
  if (pts.length && !style.hidePoints) points.push({
    id, points: pts, color, alpha: (style.pointOpacity ?? opacity) * fieldAlpha, shape: style.pointStyle, outline: style.pointOutline, size: style.pointSize ?? 5,
  });
  return surfaces.length || curves.length || points.length ? { surfaces, curves, points } : null;
}
