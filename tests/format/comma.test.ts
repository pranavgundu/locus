import { beforeAll, expect, test } from "bun:test";
import { buildDocument, readDecimalComma } from "../../src/engine/document";
import { num, value } from "../../src/lib/format";
import { recoverSavedGraph, validSavedGraph } from "../../src/io/schema";
import { DEFAULT_SETTINGS, expression, type TableRow } from "../../src/state/model";
import { pValue } from "../../src/components/expressions/Regression";
import init, { engine } from "../../src/wasm/locus_wasm.js";

const on = { ...DEFAULT_SETTINGS, fractions: false, decimalComma: true };

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});

test("a lone number with a comma reads as a decimal, anything with brackets does not", () => {
  expect(readDecimalComma("3,14")).toBe("3.14");
  expect(readDecimalComma("-0,5")).toBe("-0.5");
  expect(readDecimalComma("a=3,14")).toBe("a=3.14");
  expect(readDecimalComma("a_{1} = 2,5")).toBe("a_{1} = 2.5");
  for (const same of ["\\left(3,14\\right)", "\\left[3,14\\right]", "1,2,3", "f\\left(1,2\\right)", "3,14+1", "x+3,5", "3.14"]) expect(readDecimalComma(same)).toBe(same);
});

test("results print with a comma and lists and points switch to semicolons", () => {
  expect(num(3.14159, on)).toBe("3,1416");
  expect(num(3.14159, { ...DEFAULT_SETTINGS, fractions: false })).toBe("3.1416");
  expect(num(1e-9, on)).toBe("1×10⁻⁹");
  expect(num(2.5e-9, on)).toBe("2,5×10⁻⁹");
  expect(value({ type: "list", value: [{ type: "number", value: 1.5 }, { type: "number", value: 2 }] }, on)).toBe("[1,5; 2]");
  expect(value({ type: "point", value: [1.5, 2.25] }, on)).toBe("(1,5; 2,25)");
  expect(value({ type: "point", value: [1.5, 2.25] }, { ...DEFAULT_SETTINGS, fractions: false })).toBe("(1.5, 2.25)");
});

test("table cells and definitions read decimal commas only when the setting is on", () => {
  const table: TableRow = { id: "t", kind: "table", columns: [
    { id: "x", latex: "x_1", values: ["1,5", "2"], color: "ink", hidden: true },
    { id: "y", latex: "y_1", values: ["3,25", "4"], color: "oxblood", hidden: false },
  ] };
  const run = (decimalComma: boolean) => {
    const doc = buildDocument([table, expression("a=0,5", "ink")], { decimalComma });
    const result = JSON.parse(engine(JSON.stringify({ operation: "scene", latex: true, document: { expressions: doc.expressions },
      viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 10 } })));
    return JSON.stringify(result.rows.map((r: { value: unknown }) => r.value));
  };
  expect(run(true)).toContain("1.5");
  expect(run(true)).toContain("3.25");
  expect(run(true)).toContain("0.5");
  expect(run(false)).not.toContain("3.25");
});

test("the setting is saved with the graph and survives recovery", () => {
  const saved = { version: 1, title: "t", rows: [expression("1", "ink")], settings: { ...DEFAULT_SETTINGS, decimalComma: true } };
  expect(recoverSavedGraph(JSON.parse(JSON.stringify(saved)))?.settings.decimalComma).toBe(true);
  expect(validSavedGraph({ ...saved, settings: { decimalComma: "yes" } })).toBe(false);
  expect(recoverSavedGraph({ ...saved, settings: { decimalComma: "yes" } })?.settings.decimalComma).toBeUndefined();
});

test("p-values keep their precision, small ones read as a bound", () => {
  expect(pValue(0.1240123)).toBe("0.12");
  expect(pValue(0.00004)).toBe("<0.0001");
});
