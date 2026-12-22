import { describe, expect, test } from "bun:test";
import { argumentIndex, callAtCaret, insideGroup, insertsWhole, completions, insertionSteps, requiredArgs, searchFunctions, signatureArgs, type FunctionInfo } from "../../src/lib/catalog";

const list: FunctionInfo[] = [
  { name: "sin", signature: "sin(x)", description: "Sine of an angle." },
  { name: "sinh", signature: "sinh(x)", description: "Hyperbolic sine." },
  { name: "atan2", signature: "atan2(y, x)", description: "Angle of the point (x, y)." },
  { name: "round", signature: "round(x, [digits])", description: "Round to the nearest integer." },
  { name: "integral", signature: "integral(f, t, a, b)", description: "Definite integral of f in t from a to b." },
  { name: "join", signature: "join(list, list, ...)", description: "Several lists as one." },
];

describe("signatures", () => {
  test("split at top-level commas only", () => {
    expect(signatureArgs("atan2(y, x)")).toEqual(["y", "x"]);
    expect(signatureArgs("round(x, [digits])")).toEqual(["x", "[digits]"]);
    expect(signatureArgs("slopefield(f(x, y))")).toEqual(["f(x, y)"]);
    expect(signatureArgs("random([n], [seed])")).toEqual(["[n]", "[seed]"]);
  });
  test("required arguments skip the optional ones", () => {
    expect(requiredArgs("round(x, [digits])")).toBe(1);
    expect(requiredArgs("integral(f, t, a, b)")).toBe(4);
    expect(requiredArgs("join(list, list, ...)")).toBe(2);
  });
  test("the argument the caret is in", () => {
    expect(argumentIndex("")).toBe(0);
    expect(argumentIndex("1,")).toBe(1);
    expect(argumentIndex("f(1,2),3,")).toBe(2);
    expect(argumentIndex("[1,2],")).toBe(1);
  });
});

describe("search", () => {
  test("prefix beats substring beats description", () => {
    expect(searchFunctions("sin", list).map((f) => f.name)).toEqual(["sin", "sinh"]);
    expect(searchFunctions("angle", list).map((f) => f.name)).toEqual(["sin", "atan2"]);
    expect(searchFunctions("tan", list).map((f) => f.name)).toEqual(["atan2"]);
  });
  test("ignores a typed parenthesis and case", () => {
    expect(searchFunctions("SIN(", list)[0].name).toBe("sin");
  });
  test("several words match separately, in the name first and then the signature or description", () => {
    const more = [...list, { name: "stdev", signature: "stdev(list)", description: "Sample standard deviation." }];
    expect(searchFunctions("std dev", more).map((f) => f.name)).toEqual(["stdev"]);
    expect(searchFunctions("deviation standard", more).map((f) => f.name)).toEqual(["stdev"]);
    expect(searchFunctions("sin x", more)[0].name).toBe("sin");
    expect(searchFunctions("sin nothing", more)).toEqual([]);
  });
  test("an empty query lists everything, or as many as asked for", () => {
    const many = Array.from({ length: 200 }, (_, i) => ({ name: `f${i}`, signature: `f${i}(x)`, description: "." }));
    expect(searchFunctions("", many)).toHaveLength(200);
    expect(searchFunctions("", list, 3)).toHaveLength(3);
  });
});

describe("completions", () => {
  test("need two letters and exclude the finished name", () => {
    expect(completions("s", list)).toEqual([]);
    expect(completions("si", list).map((f) => f.name)).toEqual(["sin", "sinh"]);
    expect(completions("sin", list).map((f) => f.name)).toEqual(["sinh"]);
  });
});

describe("insertion", () => {
  test("writes the whole name as an operator name, then an open parenthesis", () => {
    expect(insertionSteps(list[0])).toEqual([{ latex: "\\operatorname{sin}" }, { text: "(" }]);
    expect(insertionSteps({ name: "speed_at", signature: "speed_at(curve, t, a)", description: "." })[0]).toEqual({ latex: "\\operatorname{speed_{at}}" });
  });
  test("leaves a comma slot per extra required argument and puts the caret in the first", () => {
    expect(insertionSteps(list[2])).toEqual([{ latex: "\\operatorname{atan2}" }, { text: "(" }, { text: "," }, "left"]);
    expect(insertionSteps(list[4]).filter((s) => s === "left")).toHaveLength(3);
    expect(insertionSteps(list[3])).toEqual([{ latex: "\\operatorname{round}" }, { text: "(" }]);
  });
  test("names that hold a typing shortcut are never offered as a completion", () => {
    expect(insertsWhole("integral")).toBe(true);
    expect(insertsWhole("sin")).toBe(false);
  });
});

describe("callAtCaret", () => {
  test("finds the name and the argument", () => {
    expect(callAtCaret("\\operatorname{atan2}\\left(1,")).toEqual({ name: "atan2", arg: 1 });
    expect(callAtCaret("\\sin\\left(")).toEqual({ name: "sin", arg: 0 });
    // A half-open interval closes its square bracket with a round one, and the call goes on.
    expect(callAtCaret("\\operatorname{join}\\left(\\left[1,2\\right),")).toEqual({ name: "join", arg: 1 });
    expect(callAtCaret("y=mean\\left(")).toEqual({ name: "mean", arg: 0 });
    expect(callAtCaret("\\operatorname{derivative_{at}}\\left(x^{2},x,")).toEqual({ name: "derivative_at", arg: 2 });
  });
  test("the innermost open call wins, and closed ones are skipped", () => {
    expect(callAtCaret("\\operatorname{max}\\left(1,\\sin\\left(")).toEqual({ name: "sin", arg: 0 });
    expect(callAtCaret("\\operatorname{max}\\left(1,\\sin\\left(2\\right),")).toEqual({ name: "max", arg: 2 });
    expect(callAtCaret("\\sin\\left(1\\right)+")).toBeNull();
    expect(callAtCaret("x+2")).toBeNull();
  });
  test("commas inside a fraction or list do not count", () => {
    expect(callAtCaret("\\operatorname{f}\\left(\\frac{1,2}{3},\\left[1,2\\right],")).toEqual({ name: "f", arg: 2 });
  });
});

describe("insideGroup", () => {
  test("true inside an exponent, subscript, fraction or root", () => {
    expect(insideGroup("e^{ex")).toBe(true);
    expect(insideGroup("x_{a")).toBe(true);
    expect(insideGroup("\\frac{si")).toBe(true);
    expect(insideGroup("\\sqrt{x+")).toBe(true);
  });
  test("false at the top level, in brackets, in a closed group or in a set", () => {
    expect(insideGroup("y=")).toBe(false);
    expect(insideGroup("\\sin\\left(x+")).toBe(false);
    expect(insideGroup("e^{2}+")).toBe(false);
    expect(insideGroup("\\frac{1}{2}+")).toBe(false);
    expect(insideGroup("\\left\\{x<1:")).toBe(false);
  });
});
