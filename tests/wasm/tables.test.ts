import { describe, expect, test } from "bun:test";
import { expression, DEFAULT_SETTINGS, type Row } from "../../src/state/model";
import { functionHead, numberLatex, sampleXs, tableFromSamples, tableFromValue } from "../../src/lib/table";
import { sampleRequest, sampledValues } from "../../src/engine/sample";
import { checked as call } from "./engine";
import type { SceneRow } from "../../src/lib/types";

const sample = (rows: Row[], latex: string, xs: number[]) => {
  const head = functionHead(latex)!;
  return sampledValues(call(sampleRequest(rows, DEFAULT_SETTINGS, head, xs)).rows as SceneRow[], xs.length);
};

describe("function heads and sample points", () => {
  test("a function definition is recognised in both spellings", () => {
    expect(functionHead("f(x)=x^2")).toEqual({ name: "f", parameter: "x" });
    expect(functionHead("g_{1}\\left(t\\right)=t+1")).toEqual({ name: "g_{1}", parameter: "t" });
    for (const not of ["y=x^2", "x^2", "f=3", "f(x,y)=x", "f(2)=3"]) expect(functionHead(not)).toBeNull();
  });
  test("evenly spaced abscissas with both ends, no float noise", () => {
    expect(sampleXs(0, 1, 11)[3]).toBe(0.3);
    expect(sampleXs(-1, 1, 3)).toEqual([-1, 0, 1]);
    expect(sampleXs(5, 9, 1)).toEqual([5]);
    expect(() => sampleXs(0, 1, 0)).toThrow();
    expect(() => sampleXs(0, 1, 1000)).toThrow();
    expect(() => sampleXs(NaN, 1, 3)).toThrow();
  });
  test("numbers never use exponent form", () => {
    expect(numberLatex(1e-7)).toBe("1\\cdot 10^{-7}");
    expect(numberLatex(0.1 + 0.2)).toBe("0.3");
    expect(numberLatex(-2.5)).toBe("-2.5");
  });
});

describe("tables from engine values", () => {
  test("a function is sampled through the engine, using the document's other definitions", () => {
    const rows = [expression("a=2", "ink"), expression("f(x)=a\\cdot x^{2}", "ink")];
    expect(sample(rows, rows[1].kind === "expression" ? rows[1].latex : "", [-2, 0, 1.5])).toEqual([8, 0, 4.5]);
  });
  test("an undefined value is a blank cell, not a failed table", () => {
    const rows = [expression("f(x)=\\sqrt{x}", "ink")];
    const ys = sample(rows, "f(x)=\\sqrt{x}", [-1, 4]);
    expect(ys).toEqual([null, 2]);
    const table = tableFromSamples([-1, 4], ys, rows);
    expect(table.columns.map(c => c.values)).toEqual([["-1", "4"], ["", "2"]]);
  });
  test("the table's columns avoid names already in the document", () => {
    const rows = [expression("x_1=[1,2]", "ink")];
    expect(tableFromSamples([1], [2], rows).columns.map(c => c.latex)).toEqual(["x_2", "y_2"]);
  });
  test("lists and points become tables; other values do not", () => {
    const num = (value: number) => ({ type: "number", value });
    expect(tableFromValue({ type: "list", value: [num(5), num(7)] }, [])!.columns.map(c => c.values)).toEqual([["1", "2"], ["5", "7"]]);
    expect(tableFromValue({ type: "list", value: [{ type: "point", value: [1, 2] }, { type: "point", value: [3, 4.5] }] }, [])!.columns.map(c => c.values)).toEqual([["1", "3"], ["2", "4.5"]]);
    expect(tableFromValue({ type: "point", value: [1, 2] }, [])!.columns[1].values).toEqual(["2"]);
    expect(tableFromValue(num(3), [])).toBeNull();
    expect(tableFromValue({ type: "list", value: [] }, [])).toBeNull();
    expect(tableFromValue({ type: "list", value: [{ type: "point", value: [1, 2] }, num(3)] }, [])).toBeNull();
  });
});

describe("sampling reads rows as the graph does", () => {
  test("a decimal comma", () => {
    const rows = [expression("a=0,5", "ink"), expression("f(x)=a\\cdot x", "ink")];
    const head = functionHead("f(x)=a\\cdot x")!;
    const request = sampleRequest(rows, { ...DEFAULT_SETTINGS, decimalComma: true }, head, [0, 2]);
    expect(sampledValues(call(request).rows as SceneRow[], 2)).toEqual([0, 1]);
  });
  test("the graph paper's size", () => {
    const latex = "f(x)=x\\cdot \\operatorname{width}", rows = [expression(latex, "ink")];
    const request = sampleRequest(rows, DEFAULT_SETTINGS, functionHead(latex)!, [2], { width: 300, height: 200 });
    expect(sampledValues(call(request).rows as SceneRow[], 1)).toEqual([600]);
  });
  test("a regression's log mode", () => {
    const data = [expression("x_{1}=\\left[1,2,3,4\\right]", "ink"), expression("y_{1}=\\left[2,9,20,200\\right]", "ink")];
    const fit = expression("y_{1}\\sim a\\cdot b^{x_{1}}", "ink");
    const rows = [...data, { ...fit, regression: { logMode: true } } as Row, expression("f(x)=a\\cdot b^{x}", "ink")];
    expect(sample(rows, "f(x)=a\\cdot b^{x}", [1])[0]).toBeCloseTo(1.8294266541, 6);
  });
});
