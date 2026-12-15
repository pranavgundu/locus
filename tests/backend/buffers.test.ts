import { expect, test } from "bun:test";
import { pack, unpack } from "../../src/engine/backend/transfer";
import { PointBuffer, defineLazy, records } from "../../src/engine/backend/buffers";

const clone = <T>(v: T): T => structuredClone(v);
const trip = (v: unknown) => unpack(clone(pack(clone(v), [])));
const pts = (n: number, f = (i: number) => ({ x: i * 0.5, y: Math.sin(i) })) => Array.from({ length: n }, (_, i) => f(i));

const run40 = () => ({ a: pts(40), b: [pts(40)] });
const value = () => ({
  rows: [{ id: "a", graph: {
    segments: [pts(40), pts(5), pts(64)],
    extra: pts(33, i => ({ x: i, y: -i, c: i / 7 })),
    mesh: pts(50, i => ({ x: i, y: i, z: i })),
    tris: Array.from({ length: 40 }, (_, i) => [{ x: i, y: 0 }, { x: 0, y: i }, { x: i, y: i }]),
    colors: Array.from({ length: 40 }, (_, i) => [i, 0.5, 1]),
    empty: [], q: "complete", n: null, wide: pts(32, i => ({ a: i, b: 1, c: 2, d: 3 })),
  } }],
  top: pts(40),
});

test("lazy unpack deep-equals the original, key order included", () => {
  const v = value(), out = trip(v) as ReturnType<typeof value>;
  expect(clone(out)).toEqual(v); // bun's toEqual does not call getters, so read them via clone
  expect(Object.keys(out.rows[0].graph)).toEqual(Object.keys(v.rows[0].graph));
  expect(Object.keys(out.rows[0].graph.extra[0])).toEqual(["x", "y", "c"]);
  expect(Object.keys(out.rows[0].graph.segments[0][0])).toEqual(["x", "y"]);
});

test("JSON and structuredClone of lazy rows match the original", () => {
  const v = value(), out = trip(v);
  expect(JSON.stringify(out)).toBe(JSON.stringify(v));
  expect(clone(trip(v))).toEqual(v);
  expect(clone(trip(run40()))).toEqual(run40());
  expect(clone({ ...(trip(v) as { rows: { graph: object }[] }).rows[0].graph })).toEqual(v.rows[0].graph);
});

test("properties are lazy until read, then plain, and writes win", () => {
  const out = trip(value()) as ReturnType<typeof value>, g = out.rows[0].graph;
  expect(Object.getOwnPropertyDescriptor(g, "mesh")!.get).toBeFunction();
  const first = g.mesh;
  expect(g.mesh).toBe(first);
  expect(Object.getOwnPropertyDescriptor(g, "mesh")!.value).toBe(first);
  g.extra = [];
  expect(g.extra).toEqual([]);
  expect(Array.isArray(g.segments)).toBe(true);
  expect(g.segments.map(s => s.length)).toEqual([40, 5, 64]);
});

test("a packed value at the root is built eagerly", () => {
  const run = pts(40);
  expect(trip(run)).toEqual(run);
});

test("PointBuffer reports length and materialises records", () => {
  const b = new PointBuffer(["x", "y"], new Float64Array([1, 2, 3, 4]));
  expect(b.length).toBe(2);
  expect(b.materialize()).toEqual([{ x: 1, y: 2 }, { x: 3, y: 4 }]);
  expect(records(["x", "y", "z"], new Float64Array([1, 2, 3]))).toEqual([{ x: 1, y: 2, z: 3 }]);
  const o: { v?: unknown } = {};
  defineLazy(o, "v", b);
  expect(o.v).toEqual(b.materialize());
});
