import { expect, test } from "bun:test";
import { attachGeometry, decodeFrame } from "../../src/engine/backend/geometry";
import { unpack } from "../../src/engine/backend/transfer";
import { surfaceMesh } from "../../src/engine/mesh";

/** A frame as `Packed::into_frame` lays it out (crates/core/src/api/packed.rs). */
function frame(json: string, layout: string, f64: number[], f32: number[]) {
  const enc = new TextEncoder(), j = enc.encode(json), l = enc.encode(layout);
  const text = 16 + j.length + l.length, start = text + ((8 - (text % 8)) % 8);
  const out = new ArrayBuffer(start + f64.length * 8 + f32.length * 4), view = new DataView(out);
  [j.length, l.length, f64.length, f32.length].forEach((n, i) => view.setUint32(i * 4, n, true));
  new Uint8Array(out).set(j, 16);
  new Uint8Array(out).set(l, 16 + j.length);
  f64.forEach((v, i) => view.setFloat64(start + i * 8, v, true));
  f32.forEach((v, i) => view.setFloat32(start + f64.length * 8 + i * 4, v, true));
  return out;
}

test("decodeFrame splits text and aligned number buffers for any text length", () => {
  for (const pad of ["", "a", "ab", "abc", "abcdefg"]) {
    const f64 = [1.5, -2.25, 1e300], f32 = [0.5, -3];
    const got = decodeFrame(frame(`{"k":"${pad}"}`, "[null]", f64, f32));
    expect(JSON.parse(got.json).k).toBe(pad);
    expect(got.layout).toBe("[null]");
    expect([...got.f64]).toEqual(f64);
    expect([...got.f32]).toEqual(f32);
  }
  expect(decodeFrame(frame("{}", "", [], [])).layout).toBe("");
  expect(() => decodeFrame(new ArrayBuffer(8))).toThrow();
});

test("attachGeometry rebuilds polygons, vertex colors and curves like the JSON route", () => {
  const scene: any = {
    rows: [{ graph: {
      segments: [[]], polygons: [{ vertices: [] }, { vertices: [] }],
      vertex_colors: undefined,
    } }],
  };
  const f64 = [0, 1, 2, 3, /* polygon 0 */ 0, 0, 1, 0, 1, 1, /* polygon 1 */ 5, 6, 7, 8, /* colors */ 0.5, 0, 1, 0.25, -1, -1, -1, -1];
  const layout = [{
    segments: [[0, 4]], polygons: [[4, 6], [10, 4]],
    vertex_colors: { segments: [[14, 8]], contours: [], styled_contours: [], connected_paths: [], space_segments: [], connected_paths3d: [],
      points: [0, 0], points3d: [0, 0], polygons: [], polygon_mesh: [0, 0], inequality_mesh: [0, 0] },
  }];
  attachGeometry(scene, layout, new Float64Array(f64), new Float32Array(0), []);
  const graph: any = unpack(scene).rows[0].graph;
  // Compared as JSON text: the result is plain JSON data, as the JSON route's would be.
  const json = (v: unknown) => JSON.stringify(v);
  expect(json(graph.segments)).toBe(json([[{ x: 0, y: 1 }, { x: 2, y: 3 }]]));
  expect(json(graph.polygons)).toBe(json([
    { vertices: [{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 1, y: 1 }] },
    { vertices: [{ x: 5, y: 6 }, { x: 7, y: 8 }] },
  ]));
  expect(json(graph.vertex_colors)).toBe(json({
    segments: [[[0.5, 0, 1, 0.25], [-1, -1, -1, -1]]], contours: [], styled_contours: [], connected_paths: [], points: [],
    space_segments: [], connected_paths3d: [], points3d: [],
  }));
});

test("a surface packed without normals averages them from its positions, as surfaceMesh does", () => {
  // A small bumpy grid on dyadic coordinates, so f32 holds every value exactly.
  const z = (i: number, j: number) => ((i * 3 + j * 5) % 4) / 4;
  const tris: any[] = [];
  const v = (i: number, j: number) => ({ x: i / 2, y: j / 2, z: z(i, j) });
  for (let i = 0; i < 4; i++) for (let j = 0; j < 4; j++) {
    tris.push({ vertices: [v(i, j), v(i + 1, j), v(i, j + 1)], colors: null });
    tris.push({ vertices: [v(i + 1, j), v(i + 1, j + 1), v(i, j + 1)], colors: null });
  }
  const expected = surfaceMesh(tris);
  const positions = [...expected.positions];
  const scene: any = { rows: [{ graph: { surface_triangles: tris } }] };
  attachGeometry(scene, [{ surface: { positions: [0, positions.length] } }], new Float64Array(0), new Float32Array(positions), []);
  const mesh = scene.rows[0].graph.surface_mesh;
  expect(scene.rows[0].graph.surface_triangles).toBeUndefined();
  expect([...mesh.positions]).toEqual(positions);
  expect([...mesh.normals]).toEqual([...expected.normals]);
  expect(mesh.colors).toBeNull();
});

test("a surface with exact normals and colors keeps them", () => {
  const scene: any = { rows: [{ graph: { surface_triangles: [{}] } }] };
  const p = [0, 0, 0, 1, 0, 0, 0, 1, 0], n = [0, 0, 1, 0, 0, 1, 0, 0, 1], c = [1, 0, 0, 0.5, -1, -1, -1, -1, 0, 0, 1, 1];
  attachGeometry(scene, [{ surface: { positions: [0, 9], normals: [9, 9], colors: [18, 12] } }],
    new Float64Array(0), new Float32Array([...p, ...n, ...c]), []);
  const mesh = scene.rows[0].graph.surface_mesh;
  expect([...mesh.normals]).toEqual(n);
  expect([...mesh.colors]).toEqual(c);
});
