import { expect, test } from "bun:test";
import { call } from "./engine";

const viewport = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
const options = { samples: 128, discontinuity_threshold: 8, contour_resolution: 16 };

test("named paths retain restrictions, local scopes, and changing bounds in browser scenes", () => {
  for (const end of [2, 3]) {
    const document = { expressions: [
      { id: "b", source: `b=${end}` },
      { id: "P", source: "P(s)=(integral(s*t,t,0,1),s){s>1}" },
      { id: "curve", source: "P(t) for 1<t<=b" },
      { id: "polar", source: "r=2 for 0<=theta<=pi" },
    ] };
    // Continuous domains intentionally use the full scene path in workers.
    expect(call({ operation: "prepare_scene", document }).fallback).toBe(true);
    const result = call({ operation: "scene", document, viewport, options });
    const row = result.rows[2];
    expect(row.error).toBeNull();
    const points = row.graph.segments.flat();
    expect(points.length).toBeGreaterThan(5);
    for (const p of points) {
      expect(p.y).toBeGreaterThan(1); expect(p.y).toBeLessThanOrEqual(end);
      expect(2 * p.x).toBeCloseTo(p.y, 8);
    }
    expect(points.at(-1).y).toBeCloseTo(end, 8);
    const polar = result.rows[3];
    expect(polar.error).toBeNull();
    expect(polar.graph.segments.flat().some((p: any) => p.x < -1.99)).toBe(true);
    expect(polar.graph.segments.flat().every((p: any) => p.y >= -1e-8)).toBe(true);
  }
});

test("LaTeX point derivatives and scalar curve results remain usable in scenes", () => {
  const document = { expressions: [
    { id: "p", source: String.raw`P\left(t\right)=\left(t^2,t^3\right)` },
    { id: "s", source: String.raw`\operatorname{parametricslope}\left(P\left(t\right),t\right)\operatorname{with}t=2` },
    { id: "a", source: String.raw`\operatorname{parametricarea}\left(P\left(q\right),q,0,1\right)` },
    { id: "v", source: String.raw`P'\left(2\right)` },
    { id: "r", source: String.raw`r=1+\cos\theta` },
    { id: "dr", source: String.raw`\frac{dr}{d\theta}\operatorname{with}\theta=0` },
  ] };
  const result = call({ operation: "scene", latex: true, document, viewport, options });
  for (const row of result.rows) expect(row.error, row.id).toBeNull();
  expect(result.rows[1].value.value).toBeCloseTo(3, 8);
  expect(result.rows[2].value.value).toBeCloseTo(0.4, 8);
  expect(result.rows[2].missing).toEqual([]);
  expect(result.rows[3].value.value).toEqual([4, 12]);
  expect(result.rows[5].value.value).toBeCloseTo(0, 8);
});
