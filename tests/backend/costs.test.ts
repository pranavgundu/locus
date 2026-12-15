import { expect, test } from "bun:test";
import { capChunks, CostModel, lptAssign, refinementConcurrency, workerLimit } from "../../src/engine/backend/scheduling";

test("measured costs replace static weights, share one unit, and are deterministic", () => {
  const model = new CostModel();
  const items = [{ key: "a", kind: "function" }, { key: "b", kind: "implicit" }, { key: "c", kind: "function" }];
  expect(model.weights(items)).toEqual({ weights: [1, 8, 1], measured: false });
  model.record("a", 40); // a function that turned out slow
  model.record("c", 2);
  const { weights, measured } = model.weights(items);
  expect(measured).toBe(true);
  expect(weights[0]).toBe(40); expect(weights[2]).toBe(2);
  expect(weights[1]).toBeCloseTo(8 * (42 / 2)); // unmeasured: static weight at the measured ms per unit
  expect(model.weights(items)).toEqual({ weights, measured });
  // The slow function now gets a worker to itself instead of sharing with the rest.
  const bins = lptAssign([40, 2, 2, 2, 2], 2);
  expect(bins[0]).toEqual([0]); expect(bins[1]).toEqual([1, 2, 3, 4]);
  model.record("a", 10);
  expect(model.weights(items).weights[0]).toBeCloseTo(0.7 * 40 + 0.3 * 10);
});

test("a job's time is charged to its rows in proportion and adds up", () => {
  const model = new CostModel();
  const items = [{ key: "a", kind: "function" }, { key: "b", kind: "implicit" }];
  model.attribute(items, 90);
  const { weights } = model.weights(items);
  expect(weights[0]).toBeCloseTo(10); expect(weights[1]).toBeCloseTo(80);
  model.attribute([items[0]], 4);
  expect(model.weights(items).weights[0]).toBeCloseTo(0.7 * 10 + 0.3 * 4);
});

test("capChunks bounds a chunk's cost without dividing a row", () => {
  const w = [5, 5, 5, 30, 1];
  expect(capChunks([[0, 1, 2, 3, 4]], w, 12)).toEqual([[0, 1], [2], [3], [4]]);
  expect(capChunks([[3]], w, 12)).toEqual([[3]]);
  expect(capChunks([[0, 1], [], [2, 4]], w, 100)).toEqual([[0, 1], [2, 4]]);
  expect(capChunks([[0, 1, 2, 3, 4]], w, 12)).toEqual(capChunks([[0, 1, 2, 3, 4]], w, 12));
});

test("refinement concurrency and pool capacity come from one rule", () => {
  for (const cores of [1, 2, 4, 5, 8, 16, 64]) {
    const limit = workerLimit(cores);
    expect(refinementConcurrency(limit)).toBe(Math.max(4, limit));
    expect(refinementConcurrency(limit)).toBeGreaterThanOrEqual(limit);
  }
});

test("measured times are floored so a zero reading cannot zero the scale", () => {
  const model = new CostModel();
  const items = [{ key: "a", kind: "function" }, { key: "b", kind: "implicit" }];
  model.record("a", 0);
  const { weights, measured } = model.weights(items);
  expect(measured).toBe(true);
  expect(weights[0]).toBeGreaterThan(0);
  expect(weights[1]).toBeGreaterThan(weights[0]); // an unmeasured heavier kind still outweighs it
  expect(weights[1]).toBeGreaterThan(1e-3);
});
