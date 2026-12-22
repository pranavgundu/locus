import { expect, test } from "bun:test";
import { importantPoints, nearestImportantPoint, type GraphPoint } from "../../src/lib/points";
import type { GraphOutput, Item, Pt } from "../../src/lib/types";

const box = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
const item = (id: string, hidden = false): Item => ({ id, hidden, kind: "expression", latex: "", color: "blue", lineStyle: "solid", lineWidth: 2, fillOpacity: .2, pointStyle: "filled", pointSize: 4 });
const graph = (id: string, segments: Pt[][] = []): GraphOutput => ({ id, segments, points: [], contours: [], periodic_lines: [], inequality_mesh: [], connected_paths: [], polygons: [], polygon_mesh: [], boundary_style: null, styled_contours: [], data_plot: null });
const curve = (f: (x: number) => number) => Array.from({ length: 100 }, (_, i) => { const x = -5 + i * 10 / 99; return { x, y: f(x) }; });

test("parabola intercepts and refined extremum, including a tangent root", () => {
  const g = graph("a", [curve(x => (x - .37) ** 2)]);
  const { points } = importantPoints(new Map([["a", g]]), [item("a")], box);
  const minimum = points.find(p => p.kind === "minimum")!;
  expect(minimum.x).toBeCloseTo(.37, 9);
  expect(minimum.y).toBeCloseTo(0, 9);
  expect(points.filter(p => p.kind === "minimum")).toHaveLength(1);
  expect(points.find(p => p.kind === "x-intercept")?.x).toBeCloseTo(.37, 9);
  expect(points.find(p => p.kind === "y-intercept")?.y).toBeCloseTo(.37 ** 2, 2);
});

test("finds horizontal extrema on curves represented as x=f(y)", () => {
  const path = Array.from({ length: 101 }, (_, i) => { const y = -2 + i * .04; return { x: y * y, y }; });
  const { points } = importantPoints(new Map([["a", graph("a", [path])]]), [item("a")], { x_min: 0, x_max: 4, y_min: -2, y_max: 2 });
  const left = points.find(p => p.kind === "leftmost");
  expect(left?.x).toBeCloseTo(0, 8);
  expect(left?.y).toBeCloseTo(0, 8);
});

test("x=f(y) sampled as a contour still reports its leftmost point", () => {
  const path = Array.from({ length: 101 }, (_, i) => { const y = -2 + i * .04; return { x: y * y - 2, y }; });
  const g = { ...graph("a"), contours: [path] };
  const { points } = importantPoints(new Map([["a", g]]), [item("a")], box);
  const left = points.find(p => p.kind === "leftmost");
  expect(left?.x).toBeCloseTo(-2, 8);
  expect(left?.y).toBeCloseTo(0, 8);
});

test("finds maxima and crossings of different curves without duplicate endpoints", () => {
  const graphs = new Map([["a", graph("a", [curve(x => 1 - x * x)])], ["b", graph("b", [[{ x: -5, y: 0 }, { x: 5, y: 0 }]])]]);
  const { points } = importantPoints(graphs, [item("a"), item("b")], box);
  expect(points.find(p => p.kind === "maximum")?.y).toBeCloseTo(1, 8);
  const crossings = points.filter(p => p.kind === "intersection").sort((a, b) => a.x - b.x);
  expect(crossings).toHaveLength(2);
  expect(crossings[0].x).toBeCloseTo(-1, 2);
  expect(crossings[1].x).toBeCloseTo(1, 2);
  expect(crossings[0].ids).toEqual(["a", "b"]);
});

test("vertical lines intersect implicit contours; hidden graphs are excluded", () => {
  const a = graph("a", [[{ x: 2, y: -10 }, { x: 2, y: 10 }]]), b = graph("b");
  b.contours = [[{ x: -10, y: 1 }, { x: 10, y: 1 }]];
  const graphs = new Map([["a", a], ["b", b]]);
  expect(importantPoints(graphs, [item("a"), item("b")], box).points.find(p => p.kind === "intersection")).toMatchObject({ x: 2, y: 1 });
  expect(importantPoints(graphs, [item("a"), item("b", true)], box).points.some(p => p.kind === "intersection")).toBe(false);
});

test("coincident lines and flat curves do not generate isolated extrema or crossings", () => {
  const path = curve(x => x);
  const { points } = importantPoints(new Map([["a", graph("a", [path])], ["b", graph("b", [path])]]), [item("a"), item("b")], box);
  expect(points.filter(p => p.kind === "intersection")).toHaveLength(0);
  expect(importantPoints(new Map([["a", graph("a", [curve(() => 0)])]]), [item("a")], box).points.filter(p => p.kind === "minimum" || p.kind === "maximum" || p.kind === "x-intercept")).toHaveLength(0);
});

test("path breaks never bridge an asymptote and invalid points are ignored", () => {
  const g = graph("a", [[{ x: -2, y: -.5 }, { x: -.1, y: -10 }], [{ x: .1, y: 10 }, { x: 2, y: .5 }], [{ x: NaN, y: 1 }, { x: 0, y: Infinity }]]);
  expect(importantPoints(new Map([["a", g]]), [item("a")], box).points).toHaveLength(0);
});

test("identical curved paths do not report every shared vertex as an intersection", () => {
  const path = curve(x => x * x);
  const graphs = new Map([["a", graph("a", [path])], ["b", graph("b", [path])]]);
  expect(importantPoints(graphs, [item("a"), item("b")], box).points.filter(p => p.kind === "intersection")).toHaveLength(0);
});

test("periodic roots remain bounded at extreme zoom and cross other curves", () => {
  const a = graph("a"); a.periodic_lines = [{ axis: "x", offset: 0, spacing: 2 }];
  const graphs = new Map([["a", a], ["b", graph("b", [[{ x: -5, y: 1 }, { x: 5, y: 1 }]])]]);
  expect(importantPoints(graphs, [item("a"), item("b")], box).points.filter(p => p.kind === "intersection")).toHaveLength(5);
  a.periodic_lines[0].spacing = 1e-12;
  expect(importantPoints(graphs, [item("a"), item("b")], box).limited).toBe(true);
  expect(importantPoints(graphs, [item("a"), item("b")], box).points.length).toBeLessThan(250);
});

test("coordinates remain stable when zoomed far into small geometry", () => {
  const span = 1e-12;
  const graphs = new Map([["a", graph("a", [[{ x: -span, y: -span }, { x: span, y: span }]])], ["b", graph("b", [[{ x: -span, y: span }, { x: span, y: -span }]])]]);
  const { points } = importantPoints(graphs, [item("a"), item("b")], { x_min: -span, x_max: span, y_min: -span, y_max: span });
  expect(points.find(p => p.kind === "intersection")).toMatchObject({ x: 0, y: 0 });
});

test("crowded critical points select the closest dot at every zoom level", () => {
  const points: GraphPoint[] = [
    { kind: "y-intercept", ids: ["a"], x: 0, y: 0.3669 },
    { kind: "minimum", ids: ["a"], x: 0.37, y: 0.23 },
  ];
  for (const sx of [100, 1, 0.01, 0.00001]) {
    expect(nearestImportantPoint(points, { x: 0.37, y: 0.23 }, sx, sx)?.kind).toBe("minimum");
    expect(nearestImportantPoint(points, { x: 0, y: 0.3669 }, sx, sx)?.kind).toBe("y-intercept");
  }
  expect(nearestImportantPoint(points, { x: 10, y: 10 }, 100, 100)).toBeNull();
});

test("a crossing is searched for within the shorter of its two segments", () => {
  const graphs = new Map([["a", graph("a", [[{ x: -5, y: -4 }, { x: 5, y: 6 }]])], ["b", graph("b", [curve(x => x * x)])]]);
  const crossings = importantPoints(graphs, [item("a"), item("b")], box).points.filter(p => p.kind === "intersection");
  expect(crossings).toHaveLength(2);
  for (const p of crossings) expect(p.windowX!).toBeLessThan(0.2);
});
