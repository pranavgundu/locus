import { expect, test } from "bun:test";
import { formatKeyCoordinate, formatPiMultiple } from "../../src/lib/format";

test("key point coordinates read as multiples of π when they land on one", () => {
  const tol = 1e-6;
  expect(formatPiMultiple(-Math.PI, tol)).toBe("−π");
  expect(formatPiMultiple(Math.PI / 2, tol)).toBe("π/2");
  expect(formatPiMultiple((-3 * Math.PI) / 4, tol)).toBe("−3π/4");
  expect(formatPiMultiple(2 * Math.PI, tol)).toBe("2π");
  expect(formatPiMultiple(Math.PI / 6, tol)).toBe("π/6");
  // Sampled key points are close, not exact: −3.141592624 is π to within the sampling error.
  expect(formatPiMultiple(-3.141592624497696, tol)).toBe("−π");
  expect(formatPiMultiple(4 * Math.PI / 6, tol)).toBe("2π/3");
});

test("other values stay decimal", () => {
  expect(formatPiMultiple(0, 1e-6)).toBeNull();
  expect(formatPiMultiple(Math.SQRT2, 1e-6)).toBeNull();
  expect(formatPiMultiple(1, 1e-6)).toBeNull();
  expect(formatPiMultiple(3.1416, 1e-6)).toBeNull();
  expect(formatPiMultiple(Math.E, 1e-6)).toBeNull();
});

test("critical coordinates do not turn into unrelated multiples of pi at wide zoom", () => {
  for (const n of [0.37, 1, Math.SQRT2, Math.E, 3.1416, 100.1234]) {
    expect(formatKeyCoordinate(n, 4, true)).toBe(String(Number(n.toFixed(4))));
  }
  expect(formatKeyCoordinate(Math.PI, 4, true)).toBe("π");
  expect(formatKeyCoordinate(-Math.PI / 2, 4, true)).toBe("−π/2");
  expect(formatKeyCoordinate(Math.PI, 4, false)).toBe("3.1416");
  expect(formatPiMultiple(NaN, 1)).toBeNull();
  expect(formatPiMultiple(Infinity, 1)).toBeNull();
});

test("slider bounds typed as multiples of π keep reading that way", async () => {
  const { formatSliderBound } = await import("../../src/lib/format");
  const s = { decimals: 4, fractions: true, sciAbove: 6 } as Parameters<typeof formatSliderBound>[1];
  expect(formatSliderBound(2 * Math.PI, s)).toBe("2π");
  expect(formatSliderBound(Math.PI / 2, s)).toBe("π/2");
  expect(formatSliderBound(-Math.PI, s)).toBe("−π");
  expect(formatSliderBound(2 * Math.PI, s, true)).toBe("2pi");
  expect(formatSliderBound(-Math.PI / 2, s, true)).toBe("-pi/2");
  // Decimals that are merely close to a multiple of π stay decimal.
  expect(formatSliderBound(6.28318, s)).not.toContain("π");
  expect(formatSliderBound(6.28318, s, true)).toBe("6.28318");
  expect(formatSliderBound(10, s)).toBe("10");
  expect(formatSliderBound(0, s)).toBe("0");
});
