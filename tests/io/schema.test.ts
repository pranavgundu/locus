import { expect, test } from "bun:test";
import { recoverSavedGraph, validSavedGraph } from "../../src/io/schema";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, DEFAULT_VIEW, expression } from "../../src/state/model";

const graph = (row = expression("x=1", "ink", { id: "x" })) => ({
  title: "Enum validation", rows: [row], settings: { ...DEFAULT_SETTINGS },
  view: { ...DEFAULT_VIEW }, mode: "2d" as const, camera: { ...DEFAULT_CAMERA },
});

test("saved color fields and both surface bounds are validated before sampling", () => {
  const good = graph(expression("(u,v,u+v)", "ink", { colorField: "rgb(x,0,0)", surfaceDomain: { u: { min: "0", max: "1" }, v: { min: "0", max: "2" } } }));
  expect(validSavedGraph(good)).toBe(true);
  for (const patch of [{ colorField: 123 }, { surfaceDomain: {} }, { surfaceDomain: { u: { min: "0", max: "1" } } }, { hideLines: "false" }]) {
    const broken = { ...good, rows: [{ ...good.rows[0], ...patch }] };
    expect(validSavedGraph(broken)).toBe(false);
    expect(recoverSavedGraph(broken)).toBeNull();
  }
});

test("saved graph enum fields require strings rather than stringifiable arrays", () => {
  expect(validSavedGraph(graph(expression("x=1", "ink", { id: "x", lineStyle: "solid", playMode: "loop", pointStyle: "point", labelAnchor: "above" })))).toBe(true);
  for (const patch of [
    { lineStyle: ["solid"] },
    { playMode: ["loop"] },
    { pointStyle: ["point"] },
    { labelAnchor: ["above"] },
  ]) {
    expect(validSavedGraph(graph({ ...expression("x=1", "ink", { id: "x" }), ...patch }))).toBe(false);
  }
});

test("line width, point size and label size are capped", () => {
  const base = { title: "t", view: { xMin: -1, xMax: 1, yMin: -1, yMax: 1 }, rows: [] as unknown[] };
  const row = (extra: object) => ({ id: "a", kind: "expression", latex: "y=x", color: "#000000", hidden: false, lineStyle: "solid", lineWidth: 2, opacity: 1, ...extra });
  const ok = (extra: object) => validSavedGraph({ ...base, rows: [row(extra)] });
  expect(ok({})).toBe(true);
  expect(ok({ lineWidth: 1e9 })).toBe(false);
  expect(ok({ pointSize: 1e9 })).toBe(false);
  expect(ok({ labelSize: 1e9 })).toBe(false);
  expect(ok({ lineWidth: 100, pointSize: 100, labelSize: 100 })).toBe(true);
});

test("a spin saved with the camera survives validation and recovery, and a bad one is dropped", () => {
  const withSpin = (spin: unknown) => ({ ...graph(), mode: "3d", camera: { azimuth: 1, elevation: 0.4, zoom: 2, spin } });
  expect(validSavedGraph(withSpin(0.0005))).toBe(true);
  expect(recoverSavedGraph(withSpin(0.0005))?.camera).toEqual({ azimuth: 1, elevation: 0.4, zoom: 2, spin: 0.0005 });
  // Older saves have no spin and load exactly as before.
  expect(recoverSavedGraph(withSpin(undefined))?.camera).toEqual({ azimuth: 1, elevation: 0.4, zoom: 2 });
  for (const bad of [0, 5, -5, "fast", NaN, null]) expect(recoverSavedGraph(withSpin(bad))?.camera?.spin).toBeUndefined();
  expect(validSavedGraph(withSpin("fast"))).toBe(false);
});
