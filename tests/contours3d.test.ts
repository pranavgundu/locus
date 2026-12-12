import { expect, test } from "bun:test";
import { contourLevels as levels, surfaceContours as contours, type Axis } from "../src/graph/contours3d";
import { surfaceMesh } from "../src/engine/surface-mesh";

const tri = (a: number[], b: number[], c: number[]) => ({ vertices: [a, b, c].map(([x, y, z]) => ({ x, y, z })) as any });
type Tri = ReturnType<typeof tri>;
const contourLevels = (t: Tri[], count: number, axis?: Axis) => levels(surfaceMesh(t), count, axis);
const surfaceContours = (t: Tri[], count: number, axis?: Axis) => contours(surfaceMesh(t), count, axis);

test("levels are evenly spaced strictly inside the height range", () => {
  const t = [tri([0, 0, 0], [1, 0, 4], [0, 1, 0])];
  expect(contourLevels(t, 3)).toEqual([1, 2, 3]);
  expect(contourLevels(t, 0)).toEqual([]);
  expect(contourLevels([tri([0, 0, 1], [1, 0, 1], [0, 1, 1])], 5)).toEqual([]);
});

test("a plane z=x gives straight lines on the surface at each level", () => {
  const t = [tri([0, 0, 0], [4, 0, 4], [0, 4, 0]), tri([4, 0, 4], [4, 4, 4], [0, 4, 0])];
  const lines = surfaceContours(t, 3);
  expect(lines.length).toBe(6);
  for (const [p, q] of lines) {
    expect(p.z).toBe(q.z);
    expect(p.x).toBeCloseTo(p.z);
    expect(q.x).toBeCloseTo(q.z);
  }
});

test("non-finite vertices are skipped", () => {
  expect(surfaceContours([tri([0, 0, 0], [1, 0, NaN], [0, 1, 3])], 2)).toEqual([]);
});

test("vertical cross-sections hold x or y constant and stay on the surface", () => {
  const t = [tri([0, 0, 0], [4, 0, 4], [0, 4, 0]), tri([4, 0, 4], [4, 4, 4], [0, 4, 0])];
  const xs = surfaceContours(t, 3, "x");
  expect(xs.length).toBeGreaterThan(0);
  for (const [p, q] of xs) {
    expect(p.x).toBe(q.x);
    expect(p.z).toBeCloseTo(p.x);
    expect(q.z).toBeCloseTo(q.x);
  }
  for (const [p, q] of surfaceContours(t, 3, "y")) expect(p.y).toBe(q.y);
  expect(contourLevels(t, 3, "x")).toEqual([1, 2, 3]);
});
