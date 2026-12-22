import { expect, test } from "bun:test";
import { boundProblem } from "../../src/components/Settings";

const view = { xMin: -10, xMax: 10, yMin: -8, yMax: 8 };

test("a typed bound that cannot be used says why", () => {
  expect(boundProblem("xMin", -3, view, false)).toBeNull();
  expect(boundProblem("xMin", null, view, false)).toMatch(/number/);
  expect(boundProblem("yMax", Infinity, view, false)).toMatch(/number/);
  expect(boundProblem("xMin", 10, view, false)).toBe("xMin must be less than xMax.");
  expect(boundProblem("yMax", -9, view, false)).toBe("yMin must be less than yMax.");
});

test("a log axis takes only values above 0", () => {
  const log = { ...view, xMin: -1, xMax: 3 };
  expect(boundProblem("xMin", 0, log, true)).toMatch(/above 0/);
  expect(boundProblem("xMin", -5, log, true)).toMatch(/above 0/);
  expect(boundProblem("xMin", 0.01, log, true)).toBeNull();
});
