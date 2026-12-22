import { expect, test } from "bun:test";
import { gridStep, gridValues, tickLabel, tickStepFits } from "../../src/graph/ticks";

for (let exponent = -12; exponent <= 18; exponent++) {
  test(`grid spacing and labels remain finite at scale 10^${exponent}`, () => {
    const unit = 10 ** exponent;
    for (const width of [320, 800, 1600, 3840]) {
      const { major, minor } = gridStep(20 * unit / width);
      expect(major).toBeGreaterThan(0); expect(minor).toBeGreaterThan(0);
      expect(Number.isFinite(major / minor)).toBe(true);
      expect(major / (20 * unit / width)).toBeGreaterThan(40);
      expect(major / (20 * unit / width)).toBeLessThan(160);
      const values = gridValues(-10 * unit, 10 * unit, major);
      expect(values.length).toBeGreaterThan(0); expect(values.length).toBeLessThan(100);
      for (const value of values) {
        const label = tickLabel(value, major);
        expect(label).not.toMatch(/NaN|Infinity|undefined|e[+-]/);
        expect(label.length).toBeGreaterThan(0);
      }
    }
  });
}
test("tick enumeration cannot stall when the tick index exceeds safe integers", () => {
  const values = gridValues(1e18, 1e18 + 1024, 20);
  expect(values.length).toBeGreaterThan(0);
  expect(values.length).toBeLessThan(100);
  expect(new Set(values).size).toBe(values.length);
  expect(values.every((v, i) => Number.isFinite(v) && v >= 1e18 && v <= 1e18 + 1024 && (!i || v > values[i - 1]))).toBe(true);
});
test("tick enumeration includes exact boundaries and handles invalid domains", () => {
  expect(gridValues(-2, 2, 1)).toEqual([-2, -1, 0, 1, 2]);
  expect(gridValues(0, 0.3, 0.1)).toEqual([0, 0.1, 0.2, 0.3]);
  expect(gridValues(-0.3, 0, 0.1)).toEqual([-0.3, -0.2, -0.1, 0]);
  for (const args of [[1, -1, 1], [0, 1, 0], [0, 1, -1], [NaN, 1, 1], [0, Infinity, 1]]) expect(gridValues(...args as [number, number, number])).toEqual([]);
  expect(gridValues(-1e9, 1e9, 1).length).toBeLessThanOrEqual(10_000);
});
test.each([[0, 1, "0"], [-0, 1, "0"], [0.125, 0.001, "0.125"], [-2, 1, "−2"], [1e7, 1e6, "10⁷"], [-1e-6, 1e-7, "−10⁻⁶"]])("tick %s at step %s renders %s", (v, step, expected) => {
  expect(tickLabel(v as number, step as number)).toBe(expected as string);
});

test("typed tick steps are honored, labeled exactly, and fall back when they would crowd the axis", () => {
  const { parseTickStep } = require("../../src/graph/ticks");
  expect(parseTickStep("2")).toEqual({ step: 2, pi: false });
  expect(parseTickStep("pi/2").step).toBeCloseTo(Math.PI / 2);
  expect(parseTickStep("2π").pi).toBe(true);
  expect(parseTickStep("")).toBeNull();
  expect(parseTickStep("abc")).toBeNull();
  expect(parseTickStep("-1")).toBeNull();
  expect(parseTickStep("2*")).toBeNull();
  expect(parseTickStep("2*pi/3")).toEqual({ step: 2 * Math.PI / 3, pi: true });
  expect(gridStep(0.02, 90, parseTickStep("5")).major).toBe(5);
  expect(gridStep(0.02, 90, parseTickStep("0.001")).major).not.toBe(0.001);
  expect(tickLabel(0.75, 0.25)).toBe("0.75");
  expect(tickLabel(1.5 * Math.PI, Math.PI / 2, true)).toBe("3π/2");
  expect(tickLabel(-Math.PI, Math.PI / 2, true)).toBe("−π");
});

test("a typed step fits only while its gridlines keep apart", () => {
  expect(tickStepFits(1, 0.02)).toBe(true);
  expect(tickStepFits(0.0001, 0.02)).toBe(false);
});
