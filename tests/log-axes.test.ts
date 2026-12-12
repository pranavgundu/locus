import { expect, test } from "bun:test";
import { axisTicks, convertView, defaultView, logTicks, realPoint, squareUnits, viewValue } from "../src/graph/log-axes";

const labels = (lo: number, hi: number, perDecade: number) => {
  const t = logTicks(lo, hi, perDecade, 90);
  return t.major.map((v) => t.label(v));
};

test("a log axis labels decades, then 1-2-5, then every mantissa as it zooms in", () => {
  // 100 px a decade: every decade, with 2…9 as minor lines.
  expect(labels(-2, 3, 100)).toEqual(["0.01", "0.1", "1", "10", "100", "1000"]);
  const decades = logTicks(-2, 3, 100, 90);
  expect(decades.minor.length).toBe(5 * 8);
  expect(decades.minor[0]).toBeCloseTo(Math.log10(0.02), 12);
  // 400 px a decade: 1, 2 and 5.
  expect(labels(0, 1, 400)).toEqual(["1", "2", "5", "10"]);
  // 3000 px a decade: every mantissa.
  expect(labels(0, 0.5, 3000)).toEqual(["1", "2", "3"]);
});

test("zoomed out, a log axis labels every few decades", () => {
  // 20 px a decade needs five decades between labels.
  const t = logTicks(-10, 10, 20, 90);
  expect(t.major.map((v) => t.label(v))).toEqual(["10⁻¹⁰", "10⁻⁵", "1", "100000", "10¹⁰"]);
  expect(t.minor.length).toBe(21);
});

test("deep inside a decade, a log axis falls back to even values", () => {
  // 1 to 1.01 across the axis.
  const t = logTicks(0, Math.log10(1.01), 1e5, 90);
  const values = t.major.map((v) => 10 ** v);
  expect(values.length).toBeGreaterThan(2);
  const steps = values.slice(1).map((v, i) => v - values[i]);
  for (const s of steps) expect(s).toBeCloseTo(steps[0], 9);
  expect(t.label(t.major[0])).toMatch(/^1\.00\d*$/);
});

test("linear axes keep their ticks, with 0 left to the origin", () => {
  const t = axisTicks(false, -5, 5, 50, 90);
  expect(t.major).toEqual([-4, -2, 0, 2, 4]);
  expect(t.label(0)).toBeNull();
  expect(t.label(2)).toBe("2");
  expect(t.step?.major).toBe(2);
});

test("switching an axis to log keeps the positive part of the view", () => {
  const linear = { xMin: -10, xMax: 100, yMin: 0.5, yMax: 50 };
  const v = convertView(linear, { x: false, y: false }, { x: true, y: true });
  expect(v.xMax).toBeCloseTo(2, 12);
  expect(v.xMin).toBeCloseTo(-2, 12); // nothing positive below: four decades
  expect(v.yMin).toBeCloseTo(Math.log10(0.5), 12);
  expect(v.yMax).toBeCloseTo(Math.log10(50), 12);
  // Nothing positive in view at all: the default range.
  expect(convertView({ xMin: -10, xMax: -1, yMin: 0, yMax: 1 }, { x: false, y: false }, { x: true, y: false }))
    .toEqual({ xMin: -1, xMax: 3, yMin: 0, yMax: 1 });
  // And back again.
  const back = convertView(v, { x: true, y: true }, { x: false, y: false });
  expect(back.xMax).toBeCloseTo(100, 9);
  expect(back.yMin).toBeCloseTo(0.5, 12);
});

test("readouts and typed values convert, and semi-log axes do not keep square units", () => {
  expect(realPoint({ x: 2, y: -1 }, { x: true, y: false })).toEqual({ x: 100, y: -1 });
  expect(viewValue(true, 1000)).toBeCloseTo(3, 12);
  expect(viewValue(true, -1)).toBeNaN();
  expect(squareUnits({ lockAspect: true, xLog: true })).toBe(false);
  expect(squareUnits({ lockAspect: true, xLog: true, yLog: true })).toBe(true);
  expect(defaultView({ x: true, y: false })).toEqual({ xMin: -1, xMax: 3, yMin: -7, yMax: 7 });
});
