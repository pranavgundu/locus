import { expect, test } from "bun:test";
import { weldMesh } from "../../src/graph/weld";
import { LARGE_CANVAS_PIXELS, renderScale } from "../../src/graph/scale";

const f = (...v: number[]) => new Float32Array(v);

test("welds a shared edge when normals match and reproduces the soup", () => {
  const pos = f(0,0,0, 1,0,0, 0,1,0,  1,0,0, 1,1,0, 0,1,0);
  const nor = f(0,0,1, 0,0,1, 0,0,1,  0,0,1, 0,0,1, 0,0,1);
  const w = weldMesh(pos, nor, null)!;
  expect(w.positions.length / 3).toBe(4);
  const out: number[] = [], on: number[] = [];
  for (const i of w.indices) { out.push(...w.positions.subarray(i * 3, i * 3 + 3)); on.push(...w.normals.subarray(i * 3, i * 3 + 3)); }
  expect(out).toEqual(Array.from(pos));
  expect(on).toEqual(Array.from(nor));
});

test("flat-shaded corners with different normals stay separate", () => {
  const pos = f(0,0,0, 1,0,0, 0,1,0,  0,0,0, 1,0,0, 0,0,1);
  const nor = f(0,0,1, 0,0,1, 0,0,1,  0,1,0, 0,1,0, 0,1,0);
  expect(weldMesh(pos, nor, null)).toBeNull();
});

test("colors take part in the key and -0 differs from 0", () => {
  const pos = f(0,0,0, 1,0,0, 0,1,0,  0,0,0, 1,0,0, 0,1,0);
  const nor = f(0,0,1, 0,0,1, 0,0,1,  0,0,1, 0,0,1, 0,0,1);
  expect(weldMesh(pos, nor, f(1,0,0, 1,0,0, 1,0,0,  1,0,0, 1,0,0, 0,1,0))!.positions.length / 3).toBe(4);
  expect(weldMesh(f(0,0,0, 1,0,0, 0,1,0,  -0,0,0, 1,0,0, 0,1,0), nor, null)!.positions.length / 3).toBe(4);
});

test("RGBA vertices with different opacity cannot weld together", () => {
  const pos = f(0,0,0, 1,0,0, 0,1,0, 0,0,0, 1,0,0, 0,1,0);
  const nor = f(0,0,1, 0,0,1, 0,0,1, 0,0,1, 0,0,1, 0,0,1);
  const colors = f(1,0,0,1, 1,0,0,1, 1,0,0,1, 1,0,0,0.25, 1,0,0,1, 1,0,0,1);
  const welded = weldMesh(pos, nor, colors)!;
  expect(welded.positions.length / 3).toBe(4);
  expect([...welded.indices].flatMap(i => [...welded.colors!.subarray(i * 4, i * 4 + 4)])).toEqual([...colors]);
});

test("grid welds to ~1/4 of the vertices", () => {
  const N = 40, pos: number[] = [], nor: number[] = [];
  const z = (i: number, j: number) => Math.sin(i * 0.3) * Math.cos(j * 0.2);
  const v = (i: number, j: number) => { pos.push(i, j, z(i, j)); nor.push(0, 0, 1); };
  for (let i = 0; i < N; i++) for (let j = 0; j < N; j++) { v(i,j); v(i+1,j); v(i,j+1); v(i+1,j); v(i+1,j+1); v(i,j+1); }
  const w = weldMesh(f(...pos), f(...nor), null)!;
  expect(w.positions.length / 3).toBe((N + 1) * (N + 1));
  expect(w.indices.length).toBe(N * N * 6);
});

test("renderScale only drops while interacting on huge canvases", () => {
  expect(renderScale(LARGE_CANVAS_PIXELS + 1, false)).toBe(1);
  expect(renderScale(LARGE_CANVAS_PIXELS, true)).toBe(1);
  expect(renderScale(LARGE_CANVAS_PIXELS + 1, true)).toBe(0.75);
});
