import { expect, test } from "bun:test";
import { freshShadow, pickPooled, poolCapacity, shadowUpdate, stepScale } from "../src/graph/renderers/gpu-state";

test("shadowUpdate reports changes once", () => {
  const s = freshShadow(4);
  expect(shadowUpdate(s, 1, 2, 3, 0.1)).toBe(true);
  expect(shadowUpdate(s, 1, 2, 3, 0.1)).toBe(false);
  expect(shadowUpdate(s, 1, 2, 3, 0.2)).toBe(true);
  expect(shadowUpdate(s, NaN, 2, 3, 0.2)).toBe(true);
});

test("pool sizing", () => {
  expect(poolCapacity(1)).toBe(256);
  expect(poolCapacity(257)).toBe(512);
  expect(pickPooled([1024, 512, 256], 300)).toBe(1);
  expect(pickPooled([65536], 300)).toBe(-1);
  expect(pickPooled([256], 300)).toBe(-1);
});

test("scale controller", () => {
  expect(stepScale(1, 1, 40, 16, 0).scale).toBeLessThan(1);
  expect(stepScale(1, 1, 40, 16, 0).scale).toBeGreaterThanOrEqual(0.25);
  expect(stepScale(0.5, 0.5, 4, 16, 29).scale).toBe(0.625);
  expect(stepScale(0.5, 0.5, 4, 16, 3)).toEqual({ scale: 0.5, goodFrames: 4 });
  expect(stepScale(0, 1, 40, 16, 0).scale).toBe(0);
});
