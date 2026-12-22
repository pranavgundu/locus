import { expect, test } from "bun:test";
import { meshCenter, viewDepth } from "../../src/graph/renderers/3d";
import { rowGeometry, invalidateGeometry } from "../../src/graph/geometry";

test("a mesh's center is the middle of its bounding box", () => {
  expect(meshCenter(new Float32Array([0, 0, 0, 4, 2, 6, 1, 1, 1]))).toEqual([2, 1, 3]);
  expect(meshCenter(new Float32Array([]))).toEqual([0, 0, 0]);
});

const identity = () => { const m = new Float32Array(16); for (let i = 0; i < 4; i++) m[i * 5] = 1; return m; };

test("depth grows with distance from the viewer, orthographic or perspective", () => {
  // Orthographic: clip z is depth.
  const ortho = identity();
  expect(viewDepth(ortho, 1, [0, 0, 0.8])).toBeGreaterThan(viewDepth(ortho, 1, [0, 0, -0.8]));
  // Perspective: w = 1 + z/2 (a camera looking down +z), the depth buffer's z/w.
  const persp = identity(); persp[11] = 0.5;
  const near = viewDepth(persp, 1, [0, 0, -0.5]), far = viewDepth(persp, 1, [0, 0, 0.9]);
  expect(far).toBeGreaterThan(near);
  // Positions are in world units, divided by the cube's half-size first.
  expect(viewDepth(ortho, 2, [0, 0, 1.6])).toBeCloseTo(viewDepth(ortho, 1, [0, 0, 0.8]), 6);
});

test("sorting by depth puts the farther surface first whatever the row order", () => {
  const items = [{ n: "near", center: [0, 0, -0.7] }, { n: "far", center: [0, 0, 0.7] }, { n: "middle", center: [0, 0, 0.1] }] as { n: string; center: [number, number, number] }[];
  const m = identity();
  const order = (list: typeof items) => [...list].sort((a, b) => viewDepth(m, 1, b.center) - viewDepth(m, 1, a.center)).map((i) => i.n);
  expect(order(items)).toEqual(["far", "middle", "near"]);
  expect(order([...items].reverse())).toEqual(["far", "middle", "near"]);
});

function geometry(opacity: number | undefined) {
  invalidateGeometry();
  const mesh = { positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]) };
  const graph = { id: "a", color: [0.1, 0.2, 0.3], surface_mesh: mesh, segments: [], points: [], contours: [], inequality_mesh: [], connected_paths: [], polygons: [], polygon_mesh: [] };
  const result = { bounds: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 }, rows: new Map([["a", { graph }]]), doc: { styles: new Map([["a", { hidden: false, color: "prussian", opacity, lineWidth: 2.5, lineStyle: "solid" }]]) } };
  return rowGeometry("a", result as never);
}

test("a row's opacity is its surface's opacity, and a row without one is solid", () => {
  expect(geometry(0.6)!.surfaces[0].alpha).toBe(0.6);
  expect(geometry(1)!.surfaces[0].alpha).toBe(1);
  expect(geometry(undefined)!.surfaces[0].alpha).toBe(1);
});
