import { describe, expect, test } from "bun:test";
import { boxRequest, centerOrigin, cubeBox, isCube, validBox, zoomSquare, type Box3 } from "../../src/graph/box";
import { expression } from "../../src/state/model";
import { buildDocument } from "../../src/engine/document";
import { checked as call } from "./engine";

const box: Box3 = { xMin: 0, xMax: 4, yMin: -2, yMax: 2, zMin: 10, zMax: 12 };

describe("3D bounds as a box", () => {
  test("the cube is the default and round-trips through the box", () => {
    expect(isCube(cubeBox(5))).toBe(true);
    expect(isCube(box)).toBe(false);
    expect(boxRequest(cubeBox(5))).toEqual({ bounds: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 }, options: { z_min: -5, z_max: 5 } });
  });
  test("Zoom Square gives every axis the longest span around its own center", () => {
    expect(zoomSquare(box)).toEqual({ xMin: 0, xMax: 4, yMin: -2, yMax: 2, zMin: 9, zMax: 13 });
    expect(zoomSquare(cubeBox(3))).toEqual(cubeBox(3));
  });
  test("Center Origin keeps the spans and centers each axis on zero", () => {
    expect(centerOrigin(box)).toEqual({ xMin: -2, xMax: 2, yMin: -2, yMax: 2, zMin: -1, zMax: 1 });
    expect(centerOrigin(zoomSquare(box))).toEqual(cubeBox(2));
  });
  test("a box with a flat, backwards or infinite axis is not valid", () => {
    expect(validBox(box)).toBe(true);
    for (const bad of [{ zMax: 10 }, { xMax: -1 }, { yMin: NaN }, { zMax: Infinity }]) expect(validBox({ ...box, ...bad })).toBe(false);
  });
  test("the engine fills the box the request describes", () => {
    const doc = buildDocument([expression("\\sin\\left(x\\right)+\\sin\\left(y\\right)=\\sin\\left(z\\right)", "ink", { id: "s" })], { threeD: true });
    const request = boxRequest(box);
    const out = call({ operation: "scene", latex: true, viewport: request.bounds, options: { samples: 40, contour_resolution: 8, discontinuity_threshold: 8, ...request.options },
      document: { expressions: doc.expressions, three_d: true } });
    const zs = (out.rows[0].graph.surface_triangles as { vertices: { x: number; y: number; z: number }[] }[]).flatMap(t => t.vertices);
    expect(zs.length).toBeGreaterThan(0);
    const range = (f: (v: { x: number; y: number; z: number }) => number) => [Math.min(...zs.map(f)), Math.max(...zs.map(f))];
    expect(range(v => v.x)[0]).toBeGreaterThanOrEqual(-1e-9); expect(range(v => v.x)[1]).toBeLessThanOrEqual(4 + 1e-9);
    expect(range(v => v.y)[0]).toBeGreaterThanOrEqual(-2 - 1e-9); expect(range(v => v.y)[1]).toBeLessThanOrEqual(2 + 1e-9);
    expect(range(v => v.z)[0]).toBeGreaterThanOrEqual(10 - 1e-9); expect(range(v => v.z)[1]).toBeLessThanOrEqual(12 + 1e-9);
    expect(range(v => v.z)[1] - range(v => v.z)[0]).toBeGreaterThan(1.5);
  });
});
