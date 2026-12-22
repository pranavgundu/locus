import { describe, expect, test } from "bun:test";
import { buildDocument, drawsGraph, extendableTo3d, extendTo3d } from "../../src/engine/document";
import { expression, type Row } from "../../src/state/model";
import type { SceneRow } from "../../src/lib/types";
import { checked as call } from "./engine";

// Features from the Desmos help center's "Math Tools" guides (graphing, 3D and geometry).

const sceneOf = (rows: Row[], threeD = false) => {
  const doc = buildDocument(rows, { threeD });
  const viewport = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
  const options = { samples: 81, contour_resolution: 16, discontinuity_threshold: 8 };
  const out = call({ operation: "scene", latex: true, document: { expressions: doc.expressions, three_d: threeD }, viewport, options });
  return out.rows as SceneRow[];
};
const valueOf = (latex: string, threeD = false) => {
  const row = sceneOf([expression(latex, "ink")], threeD)[0];
  expect(row.error ?? null).toBeNull();
  return row.value;
};

describe("Extend to 3D", () => {
  test("offered for relations in x and y, not for definitions or rows that mention z", () => {
    expect(extendableTo3d("y=x^{2}-2")).toBe(true);
    expect(extendableTo3d("x^{2}+y^{2}\\le 4")).toBe(true);
    expect(extendableTo3d("y>x\\left\\{x>0\\right\\}")).toBe(true);
    expect(extendableTo3d("f\\left(x\\right)=x^{2}")).toBe(false);
    expect(extendableTo3d("z=x^{2}")).toBe(false);
    expect(extendableTo3d("x^{2}+y^{2}+z^{2}=1")).toBe(false);
    expect(extendableTo3d("\\left(1,2\\right)")).toBe(false);
  });

  test("adds a zero z term before any restrictions, as Desmos documents", () => {
    expect(extendTo3d("y=x^{2}-2")).toBe("y=x^{2}-2+0z");
    // Already a surface: added to, it would no longer define its radius.
    expect(extendTo3d("\\rho=3")).toBe("\\rho=3");
    expect(extendTo3d("y=x\\left\\{x>0\\right\\}\\left\\{y<2\\right\\}")).toBe("y=x+0z\\left\\{x>0\\right\\}\\left\\{y<2\\right\\}");
  });

  test("a piecewise right-hand side is part of the relation, not a restriction", () => {
    expect(extendTo3d("y=\\left\\{x>0:1,-1\\right\\}")).toBe("y=\\left\\{x>0:1,-1\\right\\}+0z");
    expect(extendTo3d("y=\\left\\{x>0\\right\\}")).toBe("y=\\left\\{x>0\\right\\}+0z");
    expect(extendTo3d("y=\\left\\{x>0:1,-1\\right\\}\\left\\{y<2\\right\\}")).toBe("y=\\left\\{x>0:1,-1\\right\\}+0z\\left\\{y<2\\right\\}");
    const [surface] = sceneOf([{ ...expression("y=\\left\\{x>0:1,-1\\right\\}", "ink"), extend3d: true }], true);
    expect(surface.error ?? null).toBeNull();
    expect(surface.graph?.surface_triangles?.length ?? 0).toBeGreaterThan(0);
  });

  test("an extended curve is a surface in 3D and stays a curve in 2D", () => {
    const row: Row = { ...expression("y=x^{2}-2", "ink"), extend3d: true };
    const [extended] = sceneOf([row], true);
    expect(extended.error ?? null).toBeNull();
    expect(extended.graph?.surface_triangles?.length ?? 0).toBeGreaterThan(0);
    const [flat] = sceneOf([row], false);
    expect(flat.graph?.segments.length ?? 0).toBeGreaterThan(0);
    expect(flat.graph?.surface_triangles?.length ?? 0).toBe(0);
    const [plain] = sceneOf([expression("y=x^{2}-2", "ink")], true);
    expect(plain.graph?.surface_triangles?.length ?? 0).toBe(0);
  });
});

describe("geometry transformations", () => {
  test("rotate follows the angle setting", () => {
    expect(valueOf("\\operatorname{rotate}\\left(\\left(1,0\\right),\\left(0,0\\right),\\frac{\\pi}{2}\\right)")).toMatchObject({ type: "point" });
    const [x, y] = (valueOf("\\operatorname{rotate}\\left(\\left(1,0\\right),\\left(0,0\\right),\\frac{\\pi}{2}\\right)") as { value: number[] }).value;
    expect(x).toBeCloseTo(0, 12);
    expect(y).toBeCloseTo(1, 12);
  });

  test("shapes move with point, scalar and matrix arithmetic", () => {
    const rows = [
      expression("P=\\operatorname{polygon}\\left(\\left(0,0\\right),\\left(1,0\\right),\\left(0,1\\right)\\right)", "ink"),
      expression("P+\\left(2,3\\right)", "ink"),
      expression("2P", "ink"),
      expression("M=\\operatorname{matrix}\\left(\\left[\\left[0,-1\\right],\\left[1,0\\right]\\right]\\right)", "ink"),
      expression("M\\cdot\\left(1,2\\right)", "ink"),
    ];
    const out = sceneOf(rows);
    for (const row of out) expect(row.error ?? null).toBeNull();
    expect(out[1].value).toMatchObject({ type: "polygon", value: { vertices: [{ x: 2, y: 3 }, { x: 3, y: 3 }, { x: 2, y: 4 }] } });
    expect(out[1].graph?.polygons.length).toBe(1);
    expect(out[2].value).toMatchObject({ type: "polygon", value: { vertices: [{ x: 0, y: 0 }, { x: 2, y: 0 }, { x: 0, y: 2 }] } });
    expect(out[4].value).toEqual({ type: "point", value: [-2, 1] });
  });

  test("a circle takes its radius from a point or a segment", () => {
    expect(valueOf("\\operatorname{circle}\\left(\\left(0,0\\right),\\left(3,4\\right)\\right)")).toMatchObject({ type: "circle", value: { radius: 5 } });
  });

  test("3D shapes translate and scale", () => {
    expect(valueOf("\\operatorname{sphere}\\left(\\left(0,0,0\\right),1\\right)+\\left(1,1,1\\right)", true))
      .toMatchObject({ type: "sphere", value: { center: { x: 1, y: 1, z: 1 }, radius: 1 } });
  });
});

test("only an equation of its own makes a constant row a graph", () => {
  for (const latex of ["2+2", "\\sum_{n=1}^{5}n", "\\prod_{n=a_{1}}^{4}n", "x^{2}\\operatorname{with}x=3"]) expect(drawsGraph(latex, "number")).toBe(false);
  for (const latex of ["3=4", "2+3=5"]) expect(drawsGraph(latex, "bool")).toBe(false);
  expect(drawsGraph("3<4", "bool")).toBe(true);
  expect(drawsGraph("a_{1}=3", "number")).toBe(true);
  for (const latex of ["y=3", "\\sum_{n=1}^{5}x^{n}"]) expect(drawsGraph(latex, undefined)).toBe(true);
});
