import { expect, test } from "bun:test";
import { cubeNeedsSample, lodScale, sampleHalf, tierHalf } from "../../src/engine/viewport";

test("tierHalf is the smallest power of two covering h", () => {
  for (let e = -40; e <= 40; e++) {
    expect(tierHalf(2 ** e)).toBe(2 ** e);
    expect(tierHalf(2 ** e * 1.0000001)).toBe(2 ** (e + 1));
    expect(tierHalf(2 ** e * 0.75)).toBe(2 ** e);
  }
  expect(tierHalf(5)).toBe(8);
  expect(tierHalf(1e-300)).toBeGreaterThanOrEqual(1e-300);
  expect(tierHalf(1e300)).toBeGreaterThanOrEqual(1e300);
  expect(tierHalf(0)).toBe(0);
  expect(tierHalf(Infinity)).toBe(Infinity);
});

test("sampleHalf is exact once settled", () => {
  expect(sampleHalf(5, true)).toBe(5);
  expect(sampleHalf(5, false)).toBe(8);
});

test("cubeNeedsSample: live accepts covering results within the tier", () => {
  expect(cubeNeedsSample(undefined, 5, false)).toBe(true);
  expect(cubeNeedsSample({ half: 8, live: true }, 5, false)).toBe(false);
  expect(cubeNeedsSample({ half: 8, live: true }, 7.9, false)).toBe(false);
  expect(cubeNeedsSample({ half: 8, live: true }, 8.5, false)).toBe(true);   // zoomed out past it
  expect(cubeNeedsSample({ half: 8, live: true }, 3.9, false)).toBe(true);   // zoomed in a tier: too coarse
  expect(cubeNeedsSample({ half: 5, live: false }, 4.5, false)).toBe(false); // exact result still covers
  expect(cubeNeedsSample({ half: 5, live: false }, 5.5, false)).toBe(true);
});

test("cubeNeedsSample: settled wants exact full-density result", () => {
  expect(cubeNeedsSample({ half: 5, live: false }, 5, true)).toBe(false);
  expect(cubeNeedsSample({ half: 8, live: true }, 8, true)).toBe(true); // tier == exact but reduced density
  expect(cubeNeedsSample({ half: 8, live: false }, 5, true)).toBe(true);
});

test("lodScale", () => {
  expect(lodScale(true, 8, 5)).toEqual({ samples: 1, grid: 1, volume: 1 });
  const s = lodScale(false, 8, 8, 0.25);
  expect(s.samples).toBeCloseTo(0.25); expect(s.grid).toBeCloseTo(0.5); expect(s.volume).toBeCloseTo(0.25 ** (1 / 3));
  // tier larger than the cube: compensates, never above rest density
  const t = lodScale(false, 8, 4.1, 0.25);
  expect(t.grid).toBeCloseTo(0.5 * 8 / 4.1);
  expect(t.samples).toBeLessThanOrEqual(1); expect(t.grid).toBeLessThanOrEqual(1); expect(t.volume).toBeLessThanOrEqual(1);
  expect(lodScale(false, 8, 4.1, 1)).toEqual({ samples: 1, grid: 1, volume: 1 });
});
