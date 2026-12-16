import { describe, expect, test } from "bun:test";
import { expression } from "../../src/state/model";
import { importantPoints } from "../../src/lib/points";
import { nearestIndex, neighbourKey, plainLatex, spoken, stepIndex, summarize, tracePath, TRACE_STEPS } from "../../src/graph/access";
import { sceneOf } from "./scene";
import type { Item } from "../../src/lib/types";

const box = { x_min: -4, x_max: 4, y_min: -3, y_max: 6 };
const fmt = { decimals: 4, radians: true };
const curve = (latex: string) => {
  const row = expression(latex, "ink", { id: "c" });
  const graph = sceneOf([row]).get("c")!.graph!;
  const keys = importantPoints(new Map([["c", graph]]), [{ id: "c", kind: "expression", hidden: false } as Item], box).points;
  return { graph, keys, path: tracePath([graph], box) };
};

describe("keyboard trace along a curve", () => {
  const { path } = curve("y=x^2-1");
  test("the path is ordered, inside the view and about TRACE_STEPS long across it", () => {
    expect(path.length).toBeGreaterThan(TRACE_STEPS / 3);
    expect(path.length).toBeLessThan(TRACE_STEPS * 3);
    for (let i = 1; i < path.length; i++) expect(path[i].x).toBeGreaterThanOrEqual(path[i - 1].x);
    for (const p of path) { expect(p.x).toBeGreaterThanOrEqual(box.x_min); expect(p.y).toBeLessThanOrEqual(box.y_max); expect(p.y).toBeCloseTo(p.x * p.x - 1, 1); }
  });
  test("stepping stops at both ends and starts near the requested x", () => {
    expect(stepIndex(path, 0, -1)).toBe(0);
    expect(stepIndex(path, path.length - 1, 1)).toBe(path.length - 1);
    expect(stepIndex(path, 3, 5)).toBe(8);
    expect(Math.abs(path[nearestIndex(path, 0)].x)).toBeLessThan(0.2);
  });
  test("a straight line, drawn as one edge past the view, still gives steps across it", () => {
    const { path: line } = curve("y=x+1");
    expect(line.length).toBeGreaterThan(TRACE_STEPS / 3);
    expect(line[0].x).toBeCloseTo(-4); expect(line[line.length - 1].y).toBeCloseTo(5);
    for (const p of line) expect(p.y).toBeCloseTo(p.x + 1, 9);
  });
  test("a graph with no polyline has an empty path rather than an error", () => {
    expect(tracePath([], box)).toEqual([]);
    expect(tracePath([{ segments: [], contours: [], points: [] } as never], box)).toEqual([]);
    expect(tracePath([{ segments: [[{ x: 0, y: 0 }, { x: 1, y: 1 }]], contours: [], points: [] } as never], { x_min: 1, x_max: 1, y_min: 0, y_max: 1 })).toEqual([]);
  });
  test("up and down jump between key points in x order", () => {
    const { keys } = curve("y=x^2-1");
    const xs = keys.filter(k => k.kind === "x-intercept").map(k => k.x).sort((a, b) => a - b);
    expect(xs.length).toBe(2);
    expect(neighbourKey(keys, -10, 1)!.x).toBeCloseTo(-1, 2);
    expect(neighbourKey(keys, 10, -1)!.x).toBeCloseTo(1, 2);
    expect(neighbourKey(keys, 10, 1)).toBeNull();
    const first = neighbourKey(keys, -10, 1)!, second = neighbourKey(keys, first.x, 1)!;
    expect(second.x).toBeGreaterThan(first.x);
  });
});

describe("spoken curve summary", () => {
  test("a parabola reports its extent, intercepts and minimum from the key points", () => {
    const { keys, path } = curve("y=x^2-1");
    const text = summarize({ name: "y equals x squared minus 1", path, keyPoints: keys, format: fmt });
    // The view is 9 tall, so the visible part of the parabola is narrower than the view.
    expect(text).toMatch(/x runs from minus 2\.6\d* to 2\.6\d*/);
    expect(text).toMatch(/y from minus 1 to 6/);
    expect(text).toMatch(/x-intercepts at x: minus 1; 1/);
    expect(text).toMatch(/y-intercept at y: minus 1/);
    expect(text).toMatch(/local minimum at: x 0, y minus 1/);
    expect(text).not.toContain("maximum");
  });
  test("a curve without features says so, and an untraceable one says that", () => {
    const { keys, path } = curve("y=x+1");
    expect(summarize({ name: "line", path, keyPoints: keys.filter(k => k.kind !== "x-intercept" && k.kind !== "y-intercept"), format: fmt })).toContain("No intercepts or turning points in view.");
    expect(summarize({ name: "shading", path: [], keyPoints: [], format: fmt })).toContain("cannot be traced");
  });
  test("long lists are cut with a count", () => {
    const keyPoints = Array.from({ length: 7 }, (_, i) => ({ x: i, y: 0, kind: "x-intercept" as const, ids: ["c"] }));
    expect(summarize({ name: "sine", path: [{ x: 0, y: 0 }, { x: 6, y: 0 }], keyPoints, format: fmt })).toContain("and 3 more");
  });
  test("numbers and expressions are spoken without symbols a reader skips", () => {
    expect(spoken(-2.5, fmt)).toBe("minus 2.5");
    expect(plainLatex("y=x^{2}-\\frac{1}{2}")).toBe("y equals x squared minus 1 over 2");
    expect(plainLatex("f\\left(x\\right)=\\sqrt{x}")).toBe("f(x) equals square root of x");
  });
});
