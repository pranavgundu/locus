import { expect, test } from "bun:test";
import { clipSegment3D } from "../src/graph/clip3d";
import { surfaceMesh as surfaceGeometry } from "../src/engine/surface-mesh";

test("tiny 3D surfaces do not weld unrelated vertices into incorrect normals", () => {
  for (const scale of [1, 1e-8]) {
    const p = (x: number, y: number, z: number) => ({ x: x * scale, y: y * scale, z: z * scale });
    const geometry = surfaceGeometry([
      { vertices: [p(0, 0, 0), p(1, 0, 0), p(0, 1, 0)] },
      { vertices: [p(2, 0, 0), p(2, 1, 0), p(2, 0, 1)] },
    ]);
    for (let i = 0; i < 9; i += 3) expect(Array.from(geometry.normals.slice(i, i + 3))).toEqual([0, 0, 1]);
    for (let i = 9; i < 18; i += 3) expect(Array.from(geometry.normals.slice(i, i + 3))).toEqual([1, 0, 0]);
  }
});

test("shared 3D vertices still smooth mixed triangle windings without cancellation", () => {
  const geometry = surfaceGeometry([
    { vertices: [{ x: 0, y: 0, z: 0 }, { x: 1, y: 0, z: 0 }, { x: 0, y: 1, z: 0 }] },
    { vertices: [{ x: 1, y: 0, z: 0 }, { x: 0, y: 1, z: 0 }, { x: 1, y: 1, z: 0 }] },
  ]);
  // Lighting is two-sided (|n·l|), so a normal's sign is free; it must not cancel to a
  // stray direction. Each face keeps its own winding's side, consistently at every corner.
  for (let i = 0; i < geometry.normals.length; i += 3) {
    expect(geometry.normals[i]).toBe(0); expect(geometry.normals[i + 1]).toBe(0); expect(Math.abs(geometry.normals[i + 2])).toBe(1);
  }
  for (const face of [0, 1]) {
    const z = [0, 1, 2].map(j => geometry.normals[face * 9 + j * 3 + 2]);
    expect(new Set(z).size).toBe(1);
  }
});

test("3D clipping rejects off-box and invalid segments without losing cube crossings", () => {
  expect(clipSegment3D({ x: 6, y: -1, z: 0 }, { x: 6, y: 1, z: 0 }, 5)).toBeNull();
  expect(clipSegment3D({ x: NaN, y: 0, z: 0 }, { x: 0, y: 0, z: 0 }, 5)).toBeNull();
  expect(clipSegment3D({ x: -100, y: 0, z: 0 }, { x: 100, y: 0, z: 0 }, 5)).toEqual([{ x: -5, y: 0, z: 0 }, { x: 5, y: 0, z: 0 }]);
  expect(clipSegment3D({ x: -1e24, y: 0, z: 0 }, { x: 1e24, y: 0, z: 0 }, 5)).toEqual([{ x: -5, y: 0, z: 0 }, { x: 5, y: 0, z: 0 }]);
  expect(clipSegment3D({ x: -100, y: -100, z: 0 }, { x: 100, y: 100, z: 0 }, 5)).toEqual([{ x: -5, y: -5, z: 0 }, { x: 5, y: 5, z: 0 }]);
});
