import { expect, test } from "bun:test";
import { prepareStrokes, simplifyStroke } from "../../src/graph/strokes";
import type { Pt } from "../../src/lib/types";

const distance = (p: Pt, a: Pt, b: Pt, sx: number, sy: number) => {
  const dx = (b.x - a.x) * sx, dy = (b.y - a.y) * sy;
  const x = (p.x - a.x) * sx, y = (p.y - a.y) * sy;
  const t = Math.max(0, Math.min(1, (x * dx + y * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(x - t * dx, y - t * dy);
};

test("stroke simplification keeps color and alpha variation even on straight lines", () => {
  const path: Pt[] = [{ x: 0, y: 0, c: [0, 0, 0, 1] }, { x: 1, y: 1, c: [1, 0, 0, .5] },
    { x: 2, y: 2, c: [0, 0, 0, 1] }, { x: 3, y: 3, c: [0, 0, 0, 0] }, { x: 4, y: 4, c: [0, 0, 0, 1] }];
  expect(simplifyStroke(path, 100, 100)).toEqual(path);
});

test("a densely sampled quadratic uploads few strokes with bounded screen error", () => {
  for (const [sx, sy] of [[60, 40], [100, 4], [4, 100]]) {
    const path = Array.from({ length: 6000 }, (_, i) => { const x = -3 + 6 * i / 5999; return { x, y: x * x }; });
    const simplified = simplifyStroke(path, sx, sy);
    expect(simplified.length).toBeLessThan(150);
    expect(simplified[0]).toEqual(path[0]);
    expect(simplified.at(-1)).toEqual(path.at(-1));
    let worst = 0;
    for (const p of path) {
      let best = Infinity;
      for (let j = 1; j < simplified.length; j++) best = Math.min(best, distance(p, simplified[j - 1], simplified[j], sx, sy));
      worst = Math.max(worst, best);
    }
    expect(worst).toBeLessThanOrEqual(0.150001);
  }
});

test("offscreen quadratic coordinates are clipped before float32 conversion", () => {
  const bounds = { x_min: -1e8, x_max: 1e8, y_min: -1e8, y_max: 1e8 };
  const path = Array.from({ length: 6001 }, (_, i) => { const x = -1e8 + 2e8 * i / 6000; return { x, y: x * x }; });
  const paths = prepareStrokes([path], bounds, 1e-5, 1e-5);
  expect(paths.length).toBeGreaterThan(0);
  for (const p of paths.flat()) {
    expect(p.y).toBeLessThanOrEqual(1e8 + 16 / 1e-5 + 1);
    expect(Number.isFinite(Math.fround(p.y))).toBe(true);
  }
});

test("simplification preserves disconnected paths, invalid-domain breaks, corners and loops", () => {
  const box = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
  const paths = prepareStrokes([[{ x: -3, y: 0 }, { x: -2, y: 1 }, { x: NaN, y: 0 }, { x: 2, y: 1 }, { x: 3, y: 0 }]], box, 100, 100);
  expect(paths).toHaveLength(2);
  const triangle = [{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 0, y: 1 }, { x: 0, y: 0 }];
  expect(simplifyStroke(triangle, 100, 100)).toEqual(triangle);
  expect(prepareStrokes([[{ x: -1, y: 100 }, { x: 1, y: 100 }]], box, 100, 100)).toEqual([]);
});
