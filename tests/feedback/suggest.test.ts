import { describe, expect, test } from "bun:test";
import { distance, didYouMean } from "../../src/lib/suggest";

const NAMES = ["sin", "cos", "tan", "sqrt", "length", "normaldist", "derivative", "integral", "mean", "median", "histogram", "floor", "ceil", "round"];

describe("distance", () => {
  test("counts insertions, deletions, substitutions and swaps", () => {
    expect(distance("sin", "sin")).toBe(0);
    expect(distance("sinn", "sin")).toBe(1);
    expect(distance("sn", "sin")).toBe(1);
    expect(distance("sen", "sin")).toBe(1);
    expect(distance("sni", "sin")).toBe(1);
    expect(distance("kitten", "sitting")).toBe(3);
    expect(distance("", "abc")).toBe(3);
  });
});

describe("didYouMean", () => {
  const typos: [string, string | undefined][] = [
    ["sinn", "sin"], ["sni", "sin"], ["Cos", "cos"], ["tna", "tan"], ["sqtr", "sqrt"], ["sqr", "sqrt"],
    ["lenght", "length"], ["normaldst", "normaldist"], ["deriative", "derivative"], ["integrl", "integral"],
    ["histogam", "histogram"], ["flor", "floor"], ["rond", "round"],
    // too far, or a single letter: no guess
    ["foo", undefined], ["qq", undefined], ["a", undefined], ["xyzzy", undefined],
    // already a known name: not a typo
    ["sin", undefined],
  ];
  for (const [typo, want] of typos) test(`${typo} -> ${want ?? "nothing"}`, () => expect(didYouMean(typo, NAMES)).toBe(want));

  test("the user's own names win a tie against the catalog", () => {
    expect(didYouMean("gax", ["gab", "gac"])).toBe("gab");
    expect(didYouMean("gax", ["gac", "gab"])).toBe("gac");
  });
  test("a closer name beats an earlier one", () => {
    expect(didYouMean("sinn", ["sines", "sin"])).toBe("sin");
  });
  test("one-letter candidates never explain a word", () => {
    expect(didYouMean("xy", ["x", "y"])).toBeUndefined();
  });
});
