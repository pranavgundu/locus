import { expect, test } from "bun:test";
import { isNumber, pointParts, roundTo, sliderParts } from "../../src/graph/points";

test.each([
  [String.raw`\left(1,2\right)`, { prefix: "", x: "1", y: "2" }],
  [String.raw`P=\left(a,b\right)`, { prefix: "P=", x: "a", y: "b" }],
  [String.raw`P_{12}=\left(-0.5,1e-10\right)`, { prefix: "P_{12}=", x: "-0.5", y: "1e-10" }],
  [String.raw`\left(\sin\left(t\right),t^{2}\right)`, { prefix: "", x: String.raw`\sin\left(t\right)`, y: "t^{2}" }],
  [String.raw`\left(1,\min\left(a,b\right)\right)`, { prefix: "", x: "1", y: String.raw`\min\left(a,b\right)` }],
  [String.raw`\left(\frac{a}{b},\max\left(a,b\right)\right)`, { prefix: "", x: String.raw`\frac{a}{b}`, y: String.raw`\max\left(a,b\right)` }],
])("point coordinate splitting respects nested expressions: %s", (latex, expected) => {
  expect(pointParts(latex as string)).toEqual(expected);
});
test.each(["", "y=x", String.raw`\left(1\right)`, String.raw`\left(1,2,3\right)`, String.raw`\left(1,2\right),\left(3,4\right)`])("non-point %s is not draggable as one point", latex => {
  expect(pointParts(latex)).toBeNull();
});
test.each(["0", "-0", "+1", "1.", ".5", "-0.25", "1e-12", "1E+12", " 2 "])("finite numeric coordinate %s is recognized", value => {
  expect(isNumber(value)).toBe(true);
});
test.each(["", " ", "a", "1/2", "1+2", "Infinity", "NaN", "1e999", "--1", "1.2.3"])("nonnumeric coordinate %s is rejected", value => {
  expect(isNumber(value)).toBe(false);
});
for (const pixel of [1, 0.1, 0.001, 1e-8]) test(`dragged coordinates round to pixel precision ${pixel}`, () => {
  for (const value of [-123.456789, -0.000000001, 0, 0.123456789, 123.456789]) {
    const rounded = roundTo(value, pixel);
    expect(Number.isFinite(Number(rounded))).toBe(true);
    expect(Math.abs(Number(rounded) - value)).toBeLessThanOrEqual(pixel * 2);
    expect(rounded).not.toBe("-0");
    expect(sliderParts(`a=${rounded}`)?.value).toBe(Number(rounded));
  }
});
