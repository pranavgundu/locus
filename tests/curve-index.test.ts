import { expect, test } from "bun:test";
import { CurveIndex } from "../src/graph/curve-index";

const bounds = { x_min: -10, x_max: 10, y_min: -10, y_max: 10 };
test("indexed picking matches a full scan across cameras, anisotropic zoom and bucket boundaries", () => {
  const curves = Array.from({ length: 100 }, (_, i) => ({ id: String(i), owner: String(i), paths: [[
    { x: -10, y: -10 + i * 0.2 }, { x: 10, y: 10 - i * 0.1 },
  ]] }));
  const index = new CurveIndex(curves, bounds);
  for (const [sx, sy] of [[10, 10], [50, 5], [5, 100]]) for (let i = 0; i < 100; i++) {
    const p = { x: -11 + (i * 7 % 100) * 0.22, y: -11 + (i * 13 % 100) * 0.22 };
    let expected = 10;
    for (const c of curves) {
      const [a, b] = c.paths[0];
      const ax = (a.x - p.x) * sx, ay = (a.y - p.y) * sy;
      const dx = (b.x - a.x) * sx, dy = (b.y - a.y) * sy;
      const t = Math.max(0, Math.min(1, -(ax * dx + ay * dy) / (dx * dx + dy * dy)));
      expected = Math.min(expected, Math.hypot(ax + t * dx, ay + t * dy));
    }
    const hit = index.nearest(p, sx, sy, 10);
    if (expected === 10) expect(hit).toBeNull();
    else expect(hit!.d).toBeCloseTo(expected, 9);
  }
});

test("short segments, invalid points, and distant queries do not produce false hits", () => {
  const index = new CurveIndex([{ id: "g", owner: "row", paths: [
    [{ x: 0, y: 0 }, { x: 0.01, y: 0.01 }],
    [{ x: NaN, y: 0 }, { x: 0, y: 0 }],
    [{ x: 9.9, y: 9.9 }, { x: 9.9, y: 9.9 }],
  ] }], bounds);
  expect(index.nearest({ x: 0, y: 0 }, 100, 100, 5)?.owner).toBe("row");
  expect(index.nearest({ x: 9.9, y: 9.9 }, 100, 100, 5)?.d).toBe(0);
  expect(index.nearest({ x: 1000, y: 1000 }, 100, 100, 5)).toBeNull();
});

test("dense periodic families project to the closest line on either axis", () => {
  for (const axis of ["x", "y"] as const) {
    const index = new CurveIndex([{ id: "g", owner: "row", paths: [], periodic: { axis, offset: 0.001, spacing: 0.01 } }], bounds);
    const p = { x: -0.018, y: 0.022 };
    expect(index.nearest(p, 100, 100, 2)?.p[axis]).toBeCloseTo(p[axis] - 0.001, 10);
  }
});
