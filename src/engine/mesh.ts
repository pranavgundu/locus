import type { GraphOutput } from "../lib/types";

/** A surface ready for the GPU: three vertices per triangle, three floats per vertex.
 * `colors` is present when a color field painted the surface; a vertex the field
 * left unpainted has a negative red channel and takes the row's own color. Four floats per painted vertex. */
export type SurfaceMesh = { positions: Float32Array; normals: Float32Array; colors: Float32Array | null };

type Triangles = NonNullable<GraphOutput["surface_triangles"]>;

/**
 * Smooth normals. A triangle that carries the engine's exact vertex normals (the
 * gradient of a height field or implicit surface) uses them. Otherwise each corner
 * averages the face normals of the triangles that share its position.
 * The engine's meshes mix triangle windings, and some surfaces have no consistent
 * side at all (a Möbius strip), so no global orientation exists. Instead every
 * neighbour is turned toward the face being shaded before it is added. Lighting is
 * two-sided, so only that neighbours agree matters, and it holds everywhere: on
 * vertical walls, where a fixed "up" hemisphere would flip between neighbours and
 * cancel their normals into a crease, and across a one-sided surface's seam.
 */
export function surfaceMesh(tris: Triangles): SurfaceMesh {
  const n = tris.length;
  const positions = new Float32Array(n * 9), normals = new Float32Array(n * 9);
  let missing = false;
  for (let i = 0; i < n; i++) {
    const t = tris[i];
    for (let j = 0; j < 3; j++) {
      const p = t.vertices[j], k = i * 9 + j * 3;
      positions[k] = p.x; positions[k + 1] = p.y; positions[k + 2] = p.z;
      const e = t.normals?.[j];
      if (e) { normals[k] = e.x; normals[k + 1] = e.y; normals[k + 2] = e.z; } else missing = true;
    }
  }
  if (missing) {
    // Welded on exact doubles, so average from the engine's own coordinates, not the f32 copy.
    const exact = new Float64Array(n * 9), has = new Uint8Array(n);
    for (let i = 0; i < n; i++) {
      has[i] = tris[i].normals ? 1 : 0;
      for (let j = 0; j < 3; j++) { const p = tris[i].vertices[j]; exact.set([p.x, p.y, p.z], i * 9 + j * 3); }
    }
    averageNormals(exact, has, normals);
  }
  if (!tris.some((t) => t.colors)) return { positions, normals, colors: null };
  const colors = new Float32Array(n * 12).fill(-1);
  for (let i = 0; i < n; i++) {
    const c = tris[i].colors;
    if (c) for (let j = 0; j < 3; j++) colors.set([c[j].r, c[j].g, c[j].b, c[j].a], i * 12 + j * 4);
  }
  return { positions, normals, colors };
}

/** Fills the normals of triangles without exact ones from welded, mutually oriented face normals.
 * `positions` holds three xyz vertices per triangle; `exact[i]` marks triangles whose normals are
 * already set (all absent when null). Also used for packed meshes (`attachGeometry`), whose
 * positions are f32: render-only data, welded on those values. */
export function averageNormals(positions: ArrayLike<number>, exact: Uint8Array | null, normals: Float32Array) {
  const n = positions.length / 9;
  // Index exact doubles: decimal-string quantization welded unrelated vertices in
  // small meshes. The engine already shares the coordinates of adjoining vertices.
  const vertices = new Map<number, Map<number, Map<number, number>>>();
  const count: number[] = [];
  const vertex = (k: number) => {
    const x = positions[k], y = positions[k + 1], z = positions[k + 2];
    let ys = vertices.get(x);
    if (!ys) vertices.set(x, (ys = new Map()));
    let zs = ys.get(y);
    if (!zs) ys.set(y, (zs = new Map()));
    let id = zs.get(z);
    if (id === undefined) { id = count.length; zs.set(z, id); count.push(0); }
    return id;
  };
  // Face normals, area-weighted (the cross product's length), with their windings as given.
  const faces = new Float64Array(n * 3), ids = new Int32Array(n * 3).fill(-1);
  for (let i = 0; i < n; i++) {
    if (exact?.[i]) continue;
    const o = i * 9;
    const ux = positions[o + 3] - positions[o], uy = positions[o + 4] - positions[o + 1], uz = positions[o + 5] - positions[o + 2];
    const vx = positions[o + 6] - positions[o], vy = positions[o + 7] - positions[o + 1], vz = positions[o + 8] - positions[o + 2];
    faces[i * 3] = uy * vz - uz * vy; faces[i * 3 + 1] = uz * vx - ux * vz; faces[i * 3 + 2] = ux * vy - uy * vx;
    for (let j = 0; j < 3; j++) { const id = (ids[i * 3 + j] = vertex(o + j * 3)); count[id]++; }
  }
  // The faces around each vertex, as compressed rows.
  const start = new Int32Array(count.length + 1);
  for (let v = 0; v < count.length; v++) start[v + 1] = start[v] + count[v];
  const fill = start.slice(0, count.length), around = new Int32Array(start[count.length]);
  for (let k = 0; k < ids.length; k++) if (ids[k] >= 0) around[fill[ids[k]]++] = Math.floor(k / 3);
  for (let i = 0; i < n; i++) {
    if (exact?.[i]) continue;
    const fx = faces[i * 3], fy = faces[i * 3 + 1], fz = faces[i * 3 + 2];
    for (let j = 0; j < 3; j++) {
      const v = ids[i * 3 + j];
      let x = 0, y = 0, z = 0;
      for (let q = start[v]; q < start[v + 1]; q++) {
        const g = around[q], gx = faces[g * 3], gy = faces[g * 3 + 1], gz = faces[g * 3 + 2];
        const sign = fx * gx + fy * gy + fz * gz < 0 ? -1 : 1;
        x += sign * gx; y += sign * gy; z += sign * gz;
      }
      const length = Math.hypot(x, y, z) || 1, o = i * 9 + j * 3;
      normals[o] = x / length; normals[o + 1] = y / length; normals[o + 2] = z / length;
    }
  }
}

/** Replaces the engine's per-triangle records in a result with a `SurfaceMesh`, in place.
 * Run where the result is parsed (a calculation worker in the browser), so the UI thread
 * receives flat buffers instead of rebuilding hundreds of thousands of objects. The
 * buffers are added to `transfer` when given. */
export function compactSurfaces(result: unknown, transfer?: Transferable[]) {
  const graphs: unknown[] = [];
  if (Array.isArray(result)) graphs.push(...result);
  else if (result && typeof result === "object") {
    const rows = (result as { rows?: unknown }).rows;
    if (Array.isArray(rows)) for (const row of rows) graphs.push((row as { graph?: unknown } | null)?.graph);
  }
  for (const g of graphs) {
    const graph = g as GraphOutput | null | undefined;
    if (!graph || typeof graph !== "object" || !Array.isArray(graph.surface_triangles)) continue;
    const mesh = surfaceMesh(graph.surface_triangles);
    delete graph.surface_triangles;
    if (!mesh.positions.length) continue;
    graph.surface_mesh = mesh;
    transfer?.push(mesh.positions.buffer, mesh.normals.buffer, ...(mesh.colors ? [mesh.colors.buffer] : []));
  }
  return result;
}

export const triangleCount = (mesh: SurfaceMesh | undefined) => (mesh ? mesh.positions.length / 9 : 0);
