import { expect, test } from "bun:test";
import { call } from "./engine";

const num = (rows: { value?: { value?: number } }[], i: number) => rows[i].value!.value as number;
const run = (sources: string[]) => call({
  operation: "scene", latex: true, document: { expressions: sources.map((source, i) => ({ id: `r${i}`, source })) },
  viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 10 },
}).rows;

test("P(a<X<b) from cdf matches the 68% rule, and shading a tail is an inequality that evaluates", () => {
  const rows = run([
    "N=\\operatorname{normaldist}\\left(0,1\\right)",
    "N.\\operatorname{cdf}\\left(1\\right)-N.\\operatorname{cdf}\\left(-1\\right)",
    "0\\le y\\le N.\\operatorname{pdf}\\left(x\\right)\\left\\{x\\le -1\\right\\}",
  ]);
  expect(num(rows, 1)).toBeCloseTo(0.6826894921, 6);
  expect(rows[2].error).toBeNull();
});

test("the sampling distribution of a mean narrows by the square root of n", () => {
  const rows = run([
    "m=\\left[\\operatorname{mean}\\left(\\operatorname{random}\\left(30\\right)\\right)\\operatorname{for}k=\\left[1...2000\\right]\\right]",
    "\\operatorname{mean}\\left(m\\right)",
    "\\operatorname{stdev}\\left(m\\right)",
  ]);
  // uniform(0,1): mean 1/2, sd 1/sqrt(12); sd of a mean of 30 is 0.0527 (2000 draws: standard error under 2%)
  expect(Math.abs(num(rows, 1) - 0.5)).toBeLessThan(0.01);
  expect(Math.abs(num(rows, 2) - Math.sqrt(1 / 12 / 30))).toBeLessThan(0.006);
});

test("statistical plot helpers return the documented shapes", () => {
  const rows = run([
    "d=\\left[1,2,2,3\\right]",
    "\\operatorname{barplot}\\left(d\\right)",
    "\\operatorname{qqplot}\\left(d\\right)",
    "x_1=\\left[1,2,3,4,5\\right]",
    "y_1=\\left[2,4,5,4,5\\right]",
    "\\operatorname{residplot}\\left(x_1,y_1\\right)",
    "\\operatorname{length}\\left(\\operatorname{confband}\\left(x_1,y_1\\right)\\right)",
    "\\operatorname{polygon}\\left(\\operatorname{predband}\\left(x_1,y_1,0.9\\right)\\right)",
    "\\operatorname{qqplot}\\left(\\left[\\right]\\right)",
  ]);
  expect(rows[1].error).toBeNull();
  expect(rows[1].value.type).toBe("plot");
  // heights are relative frequencies: 1/4, 1/2, 1/4
  expect(rows[1].value.value.data.bins.map((b: { density: number }) => b.density)).toEqual([0.25, 0.5, 0.25]);
  expect(rows[2].value.value).toHaveLength(4);
  expect(rows[5].value.value.map((p: { value: number[] }) => p.value[1].toFixed(2))).toEqual(["-0.80", "0.60", "1.00", "-0.60", "-0.20"]);
  expect(rows[6].value.value).toBe(102);
  expect(rows[7].error).toBeNull();
  expect(rows[8].error).not.toBeNull();
});
