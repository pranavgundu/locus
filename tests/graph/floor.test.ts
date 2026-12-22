import { expect, test } from "bun:test";
import { invalidateGeometry, rowGeometry } from "../../src/graph/geometry";
import { edgeShown } from "../../src/graph/renderers/3d";

const empty = { id: "a", segments: [], points: [], contours: [], inequality_mesh: [], connected_paths: [], polygons: [], polygon_mesh: [], styled_contours: [] };
function geometry(graph: object, style: object = {}, shades: object[] = []) {
  invalidateGeometry();
  const styles = new Map([["a", { owner: "a", hidden: false, color: "#336699", opacity: 1, lineWidth: 2.5, lineStyle: "solid", ...style }]]);
  return rowGeometry("a", { mode: "3d", bounds: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 }, rows: new Map([["a", { id: "a", graph: { ...empty, ...graph } }]]), doc: { styles, shades } } as never);
}
const flat = (paths: { z: number }[][]) => paths.flat().every((p) => p.z === 0);
const corners = [{ x: 0, y: 0 }, { x: 3, y: 0 }, { x: 0, y: 3 }];

test("a polygon lies on the floor with its outline and its shading", () => {
  const g = geometry({ polygons: [{ vertices: corners }], polygon_mesh: [corners] })!;
  expect(g.surfaces.length).toBe(1);
  expect(g.surfaces[0]).toMatchObject({ flat: true, alpha: 0.18 });
  expect(g.curves.length).toBe(1);
  expect(g.curves[0].paths[0].length).toBe(4);
  expect(flat(g.curves[0].paths)).toBe(true);
});

test("vectors, slope fields and plots carry over from 2D", () => {
  expect(geometry({ connected_paths: [{ points: corners, style: "solid", show_points: false, closed: false }] })!.curves[0].paths[0].length).toBe(3);
  // An arrow's shaft and its head.
  expect(geometry({ field_segments: [{ start: { x: 0, y: 0 }, end: { x: 1, y: 1 }, magnitude: 1 }] })!.curves.length).toBe(2);
  const dots = geometry({ data_plot: { kind: "dot_plot", geometry: { stacks: [{ x: 1, count: 2 }], bin_width: 1 } } })!;
  expect(dots.points[0].points).toEqual([{ x: 1, y: 0.5, z: 0, c: undefined }, { x: 1, y: 1.5, z: 0, c: undefined }]);
});

test("the line joining a list of points is drawn only when asked for, and once", () => {
  const list = { point_list_join: true, points: corners, connected_paths: [{ points: corners, style: "solid", show_points: true, closed: false }] };
  expect(geometry(list)!.curves.length).toBe(0);
  expect(geometry(list, { connectPoints: true })!.curves.length).toBe(1);
});

test("the shaded area under a density follows the row that asks for it", () => {
  const curve = { segments: [[{ x: -5, y: 1 }, { x: 5, y: 1 }]] }, shade = { pdf: "a", lo: 0, hi: 2, owner: "a", color: "#336699" };
  expect(geometry(curve)!.surfaces.length).toBe(0);
  expect(geometry(curve, {}, [shade])!.surfaces.length).toBe(1);
});

test("the cube loses only the edges that cross in front of the graph", () => {
  const edges: [number[], number[]][] = [];
  for (const a of [-1, 1]) for (const b of [-1, 1]) edges.push([[-1, a, b], [1, a, b]], [[a, -1, b], [a, 1, b]], [[a, b, -1], [a, b, 1]]);
  const shown = (eye: number[], ortho = false) => edges.filter((e) => edgeShown(e, eye, ortho)).length;
  expect(shown([4, 3, 3])).toBe(9);
  // Level with the box, only the upright edge nearest the viewer is in the way.
  expect(shown([4, 4, 0.5])).toBe(11);
  // From straight above, and head on to a face, nothing is.
  expect(shown([0, -0.006, 6])).toBe(12);
  expect(shown([0, -0.006, 6], true)).toBe(12);
  expect(shown([6, 0.2, 0.2])).toBe(12);
});
