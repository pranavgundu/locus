import { expect, test } from "bun:test";
import { graphWeight, lptAssign } from "../../src/engine/backend/scheduling";
import { cpuOnlyGraphIds } from "../../src/engine/scene";

test("lptAssign spreads heavy graphs and is deterministic", () => {
  const w = [8, 1, 8, 1, 1, 8];
  const bins = lptAssign(w, 3);
  expect(bins).toEqual(lptAssign(w, 3));
  expect(bins.map(b => b.reduce((s, i) => s + w[i], 0))).toEqual([9, 9, 9]);
  expect(bins.flat().sort()).toEqual([0, 1, 2, 3, 4, 5]);
  expect(lptAssign([1, 1], 5).filter(b => b.length).length).toBe(2);
  expect(graphWeight("implicit")).toBe(8);
  expect(graphWeight("function")).toBe(1);
});

test("cpuOnlyGraphIds picks only graphs whose own style needs CPU", () => {
  const styles = new Map<string, { lineStyle: string; colorField?: unknown }>([
    ["a", { lineStyle: "solid" }], ["b", { lineStyle: "dashed" }], ["c", { lineStyle: "solid", colorField: {} }]]);
  expect(cpuOnlyGraphIds(styles)).toEqual(["b", "c"]);
});
