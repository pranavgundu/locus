import { expect, test } from "bun:test";
import { expression, type Row } from "../../src/state/model";
import { sceneOf } from "./scene";

test("dynamic point labels resolve LaTeX interpolations, pairing list values with their points", () => {
  const rows: Row[] = [
    { ...expression("a=3", "ink"), id: "a" },
    { ...expression("L=\\left[1,2,3\\right]", "ink"), id: "l" },
    { ...expression("\\left(L,L^{2}\\right)", "ink"), id: "p", label: "L=${L} of ${\\operatorname{total}\\left(L\\right)}" },
    { ...expression("\\left(a,0\\right)", "ink"), id: "q", label: "half a is ${\\frac{a}{2}:.1f}" },
    { ...expression("\\left(1,1\\right)", "ink"), id: "plain", label: "({x}, {y})" },
  ];
  const scene = sceneOf(rows);
  expect(scene.get("p")?.labels).toEqual([
    { x: 1, y: 1, text: "L=1 of 6" }, { x: 2, y: 4, text: "L=2 of 6" }, { x: 3, y: 9, text: "L=3 of 6" },
  ]);
  expect(scene.get("q")?.labels).toEqual([{ x: 3, y: 0, text: "half a is 1.5" }]);
  // Coordinate-only templates stay on the fast frontend path.
  expect(scene.get("plain")?.labels).toBeUndefined();
});
