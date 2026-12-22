import { expect, test } from "bun:test";
import { resultFormat } from "../../src/lib/decimals";
import { formatSliderBound, num, regression, value } from "../../src/lib/format";
import { DEFAULT_SETTINGS, expression, type Row } from "../../src/state/model";

const s = DEFAULT_SETTINGS;
const show = (n: number, latex: string, rows: Row[] = []) => num(n, resultFormat(latex, s, rows));

test("a fraction is shown only for a number that equals one", () => {
  expect(num(1 / 2, s)).toBe("1/2");
  expect(num(451 / 6, s)).toBe("451/6");
  expect(num(1234 + 1 / 7, s)).toBe("8639/7");
  // √2·10⁸ + 1/3 + sin(12345) is irrational, though 3676955245/26 comes within 10⁻⁴ of it.
  const n = 1 / 3 + Math.SQRT2 * 1e8 + Math.sin(12345);
  expect(num(n, { ...s, sciAbove: 12 })).not.toContain("/");
});

test("statistics and decimal input read as decimals, exact input as fractions", () => {
  expect(show(5 / 6, "\\frac{1}{3}+\\frac{1}{2}")).toBe("5/6");
  expect(show(0.1 + 0.2, "0.1+0.2")).toBe("0.3");
  expect(show(451 / 6, "\\operatorname{mean}\\left(L\\right)")).toBe("75.1667");
  expect(show(441 / 5, "\\operatorname{quantile}\\left(L,q\\right)")).toBe("88.2");
});

test("a result that uses a decimal, a statistic or a fit is a decimal too", () => {
  const rows = [expression("c=2b", "ink"), expression("b=a+1", "ink"), expression("a=0.5", "ink"), expression("k=3", "ink"),
    expression("y_{1}\\sim mx_{1}+d", "ink")];
  expect(show(1 / 3, "\\frac{c}{9}", rows)).toBe("0.3333");
  expect(show(1 / 3, "\\frac{1}{k}", rows)).toBe("1/3");
  expect(show(70 + 1 / 30, "6m+d", rows)).toBe("70.0333");
});

test("summaries and fitted parameters are decimals", () => {
  expect(value({ type: "stats", value: { count: 3, mean: 7 / 3, median: 2, std_dev_sample: 1.5, min: 1, q1: 1, q3: 4, max: 4 } }, s)).toContain("mean 2.3333");
  const fit = { parameters: [{ name: "b", value: 721 / 15 }], r_squared: 1 } as unknown as Parameters<typeof regression>[0];
  expect(regression(fit, s).params[0].value).toBe("48.0667");
});

test("slider bounds are decimals, and a huge one is not a multiple of π", () => {
  expect(formatSliderBound(0.3, s)).toBe("0.3");
  expect(formatSliderBound(-1234.75, s)).toBe("−1234.75");
  expect(formatSliderBound(1e30, s)).toBe("1×10³⁰");
  expect(formatSliderBound(1e30, s, true)).toBe("1e+30");
  expect(formatSliderBound(100 * Math.PI, s)).toBe("100π");
});
