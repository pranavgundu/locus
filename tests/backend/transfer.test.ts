import { expect, test } from "bun:test";
import { pack, unpack } from "../../src/engine/backend/transfer";

const clone = <T>(value: T): T => structuredClone(value);
const roundTrip = (value: unknown) => {
  const transfer: Transferable[] = [];
  const packed = pack(clone(value), transfer);
  return { packed, transfer, // structuredClone reads the lazy getters; bun's toEqual does not.
    out: clone(unpack(clone(packed))) };
};

test("numeric record runs travel as transferable buffers and rebuild identically", () => {
  const curve = Array.from({ length: 500 }, (_, i) => ({ x: i * 0.1 - 25, y: Math.sin(i) }));
  const mesh = Array.from({ length: 40 }, (_, i) => ({ x: i, y: -i, z: i / 3 }));
  const value = { rows: [{ id: "a", graph: { segments: [curve, curve.slice(0, 3)], points3d: mesh, quality: "complete" } }] };
  const { packed, transfer, out } = roundTrip(value);
  expect(transfer).toHaveLength(2);
  const segments = (packed as { rows: { graph: { segments: unknown[] } }[] }).rows[0].graph.segments;
  expect((segments[0] as { data: unknown }).data).toBeInstanceOf(Float64Array);
  expect(segments[1]).toEqual(curve.slice(0, 3));
  expect(out).toEqual(value);
  expect(Object.keys((out as typeof value).rows[0].graph.points3d[0])).toEqual(["x", "y", "z"]);
});

test("exact doubles, negative zero and extreme magnitudes survive", () => {
  const values = [0.1 + 0.2, -0, 1e308, -5e-324, 2 ** 53 + 2, Math.PI];
  const run = Array.from({ length: 64 }, (_, i) => ({ x: values[i % values.length], y: i }));
  const out = roundTrip(run).out as typeof run;
  out.forEach((p, i) => expect(Object.is(p.x, run[i].x)).toBe(true));
});

test("anything that is not a uniform all-number record run is sent unchanged", () => {
  const n = 64;
  const cases = [
    Array.from({ length: n }, (_, i) => ({ x: i, y: i === 7 ? null : i })),            // a null value
    Array.from({ length: n }, (_, i) => (i === 9 ? { y: i, x: i } : { x: i, y: i })),  // key order differs
    Array.from({ length: n }, (_, i) => (i === 3 ? { x: i } : { x: i, y: i })),        // missing key
    Array.from({ length: n }, (_, i) => ({ x: i, y: i, label: "p" })),                // a string field
    Array.from({ length: n }, (_, i) => (i === 4 ? [i] : [i, i])),                     // tuples of unequal length
    Array.from({ length: n }, (_, i) => [{ x: i, y: i }, { x: i, y: i === 2 ? "a" : i }]), // a non-number in a record tuple
    Array.from({ length: n }, (_, i) => i),                                            // plain numbers
    Array.from({ length: 5 }, (_, i) => ({ x: i, y: i })),                              // too short to bother
  ];
  for (const value of cases) {
    const { transfer, out } = roundTrip({ value });
    expect(transfer).toHaveLength(0);
    expect(out).toEqual({ value });
  }
});

test("an object that looks like a packed marker but is engine data is not misread", () => {
  const value = { __locusPackedRecords: ["x"], data: [1, 2, 3] };
  expect(roundTrip(value).out).toEqual(value);
});

test("record shapes other than points take the general path with the same keys and order", () => {
  for (const make of [(i: number) => ({ lo: i, hi: i + 1 }), (i: number) => ({ t: i, x: -i, y: i / 2, w: 1 }), (i: number) => ({ v: i })]) {
    const run = Array.from({ length: 50 }, (_, i) => make(i));
    const { transfer, out } = roundTrip(run);
    expect(transfer).toHaveLength(1);
    expect(out).toEqual(run);
    expect(Object.keys((out as object[])[0])).toEqual(Object.keys(run[0]));
  }
});

test("triangles and color tuples travel as buffers and rebuild identically", () => {
  const triangles = Array.from({ length: 80 }, (_, i) => [{ x: i, y: -i }, { x: i + 0.5, y: -0 }, { x: 1e-300, y: i / 7 }]);
  const colors = Array.from({ length: 80 }, (_, i) => [i / 80, 0.5, -1]);
  const value = { graph: { inequality_mesh: triangles, inequality_mesh_colors: colors } };
  const { transfer, out } = roundTrip(value);
  expect(transfer).toHaveLength(2);
  expect(out).toEqual(value);
  const mesh = (out as typeof value).graph.inequality_mesh;
  expect(Object.is(mesh[5][1].y, -0)).toBe(true);
  expect(Object.keys(mesh[0][0])).toEqual(["x", "y"]);
});
