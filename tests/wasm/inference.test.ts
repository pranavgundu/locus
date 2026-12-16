// The numbers quoted in the guide's statistics page, the intro-stats tutorial and docs/HELP.md,
// so the documentation cannot drift from the engine.
import { describe, expect, test } from "bun:test";
import { call } from "./engine";

const flat = (x: any): any => Array.isArray(x) ? x.map(flat) : x && typeof x === "object" && "value" in x ? flat(x.value) : x;
const ev = (source: string) => flat(call({ operation: "evaluate", source }).value);

const L = "[52,58,61,63,64,66,67,68,70,71,71,72,73,74,75,75,76,77,78,79,80,81,82,83,85,86,88,90,93,97]";
const A = "[62,70,75,68,80,73]";
const B = "[71,78,85,74,88,79]";

const cases: [string, number | number[], number?][] = [
  // statistics page
  ["ttest([1,2,3,4,5],[2,4,6,8,10]).p", 0.1075312],
  ["ttest([1,2,3,4,5],[2,4,6,8,10]).score", -1.8973666],
  ["ttest([1,2,3,4,5],[2,4,6,8,10]).dof", 5.8823529],
  ["ttest([1,2,3,4,5],[2,4,6,8,10]).estimate", -3],
  ["ttest([1,2,3,4,5],[2,4,6,8,10]).null(-3).p", 1],
  ["ttest(25,5,2,30,6,3).p", 0.1465464],
  ["ztest([1,2,3],1,[4,5,6],2).p", 0.0201368],
  ["zproptest(45,100).p", 0.3173105],
  ["zproptest(45,100).null(0.4).p", 0.3074342],
  ["zproptest(45,100,60,100).p", 0.0336721],
  ["zproptest(45,100,60,100).estimate", -0.15],
  ["chisqtest([10,30],[20,25]).score", 3.5058923],
  ["chisqtest([10,30],[20,25]).dof", 1],
  ["chisqtest([10,30],[20,25]).p", 0.0611509],
  ["chisqgof([30,20,25,25],[25,25,25,25]).p", 0.5724067],
  ["chisqgof([30,20,25,25]).p", 0.5724067],
  ["ttest([1,2,3,4,5]).conf(0.99)", [-0.2555867, 6.2555867]],
  ["mad([2,4,4,7,9])", 2.24],
  ["stdev([2,4,4,7,9])", 2.7748874],
  ["quartile([1,2,3,4,5,6,7,8],1)", 2.5],
  ["quantile([1,2,3,4,5,6,7,8],0.25)", 2.75],
  ["nsolve(x^2-2,x,0,2)", 1.4142136],
  ["limit(sin(x)/x,x,0)", 1],
  // tutorial
  [`mean(${L})`, 75.1666667], [`median(${L})`, 75], [`stdev(${L})`, 10.4554336], [`stdevp(${L})`, 10.2796995],
  [`stats(${L}).q1`, 68.5], [`stats(${L}).q3`, 81.75], [`quantile(${L},0.9)`, 88.2],
  [`ttest(${L}).null(70).score`, 2.7066308], [`ttest(${L}).null(70).dof`, 29], [`ttest(${L}).null(70).p`, 0.0112699],
  [`ttest(${L}).null(70).lower`, 71.2625436], [`ttest(${L}).null(70).upper`, 79.0707897],
  [`mean(${A})`, 71.3333333], [`mean(${B})`, 79.1666667],
  [`ttest(${A},${B}).estimate`, -7.8333333], [`ttest(${A},${B}).score`, -2.1501798], [`ttest(${A},${B}).p`, 0.0570876],
  [`ttest(${A},${B}).lower`, -15.9523473], [`ttest(${A},${B}).upper`, 0.2856807], [`ttest(${A},${B}).pleft`, 0.0285438],
  [`ttest(${A},${B}).conf(0.9)`, [-14.4373371, -1.2293296]],
  ["zproptest(45,100).lower", 0.352493], ["zproptest(45,100).upper", 0.547507],
  ["chisqtest([20,30],[30,20]).p", 0.0455003],
  ["corr([1,2,3,4,5,6,7,8,9,10],[52,55,61,60,68,71,70,78,82,85])", 0.9866594],
  // the least-squares line of the tutorial's table: slope m = cov/var, intercept b = mean(y) - m mean(x), and m*6+b
  ["cov([1,2,3,4,5,6,7,8,9,10],[52,55,61,60,68,71,70,78,82,85])/var([1,2,3,4,5,6,7,8,9,10])", 3.6606061],
  ["mean([52,55,61,60,68,71,70,78,82,85])-3.6606060606*5.5", 48.0666667],
  ["3.6606060606*6+48.0666666667", 70.030303],
];

describe("documented inference numbers", () => {
  for (const [source, expected] of cases) test(source.length > 70 ? `${source.slice(0, 60)}...` : source, () => {
    const value = ev(source);
    const want = Array.isArray(expected) ? expected : [expected];
    const got = Array.isArray(value) ? value : [value];
    expect(got).toHaveLength(want.length);
    got.forEach((v: number, i: number) => expect(Math.abs(v - want[i])).toBeLessThan(1e-6 * Math.max(1, Math.abs(want[i]))));
  });

  test("the tests read the same through the statistics operation, with a level and a tail", () => {
    const welch = call({ operation: "statistics", request: { operation: "welch_t_test", a: [1, 2, 3, 4, 5], b: [2, 4, 6, 8, 10], level: 0.9, tail: "Left" } });
    expect(welch.p_value).toBeCloseTo(0.0537656, 6);
    expect(welch.confidence_interval.level).toBe(0.9);
    const slope = call({ operation: "statistics", request: { operation: "regression_slope_t_test", x: [1, 2, 3, 4, 5, 6], y: [2.1, 3.9, 6.2, 7.8, 10.1, 12.2], null_slope: 0, level: 0.95, tail: "Both" } });
    expect(slope.estimate).toBeCloseTo(2.02, 10);
    expect(slope.standard_error).toBeCloseTo(0.0427618, 6);
    expect(slope.degrees_freedom).toBe(4);
    const chi = call({ operation: "statistics", request: { operation: "chi_square_independence", observed: [10, 20, 30, 25], rows: 2, columns: 2 } });
    expect(chi.p_value).toBeCloseTo(0.0611509, 6);
  });
});
