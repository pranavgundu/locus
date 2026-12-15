import { expect, test } from "bun:test";
import { clipPaths } from "../../src/engine/refinement";
import { paintVertices } from "../../src/engine/colors";
import { prepareStrokes } from "../../src/graph/strokes";
import type { GraphOutput, Pt } from "../../src/lib/types";

const graph = (extra: Partial<GraphOutput>) => ({ id: "g", segments: [], points: [], contours: [], styled_contours: [], connected_paths: [], ...extra }) as unknown as GraphOutput;

test("engine vertex colors move onto their points, skipping uncovered vertices", () => {
  const g = graph({
    segments: [[{ x: 0, y: 0 }, { x: 1, y: 1 }]],
    points: [{ x: 2, y: 2 }],
    vertex_colors: { segments: [[[1, 0, 0], [-1, -1, -1]]], points: [[0, 0, 1]] } as GraphOutput["vertex_colors"],
  });
  paintVertices(g);
  expect(g.segments[0][0].c).toEqual([1, 0, 0]);
  expect(g.segments[0][1].c).toBeUndefined();
  expect(g.points[0].c).toEqual([0, 0, 1]);
  expect(g.vertex_colors).toBeUndefined();
});

test("clipping a colored stroke blends the color at the cut", () => {
  const path: Pt[] = [{ x: -2, y: 0, c: [0, 0, 0] }, { x: 2, y: 0, c: [1, 1, 1] }];
  const [clipped] = clipPaths([path], { x_min: -1, x_max: 1, y_min: -1, y_max: 1 });
  expect(clipped[0].c![0]).toBeCloseTo(0.25);
  expect(clipped[1].c![0]).toBeCloseTo(0.75);
});

test("stroke preparation keeps vertex colors", () => {
  const path: Pt[] = Array.from({ length: 50 }, (_, i) => ({ x: i, y: Math.sin(i), c: [i / 49, 0, 0] as [number, number, number] }));
  const out = prepareStrokes([path], { x_min: -1, x_max: 60, y_min: -2, y_max: 2 }, 10, 10, 0);
  expect(out[0].every((p) => p.c)).toBe(true);
});
