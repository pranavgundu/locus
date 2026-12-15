import { expect, test } from "bun:test";
import { build2D } from "../../src/graph/layers";
import { periodicPattern } from "../../src/graph/renderers/2d";
import { needsSampling } from "../../src/engine/viewport";
import type { SceneResult } from "../../src/engine/scene";
import type { GraphOutput } from "../../src/lib/types";

function scene(patch: Partial<GraphOutput>, center = 0): SceneResult {
  const graph: GraphOutput = { id: "g", segments: [], points: [], contours: [], periodic_lines: [], inequality_mesh: [], connected_paths: [], polygons: [], polygon_mesh: [], boundary_style: null, styled_contours: [], data_plot: null, ...patch };
  return { mode: "2d", seq: 1, bounds: { x_min: center - 10, x_max: center + 10, y_min: center - 10, y_max: center + 10 },
    rows: new Map([["g", { id: "g", error: null, value: null, missing: [], graph }]]),
    doc: { expressions: [{ id: "g", source: "test" }], regressions: {}, shades: [], colors: {}, styles: new Map([["g", { owner: "g", color: "#123456", hidden: false, opacity: 1, lineWidth: 2.5, lineStyle: "solid" }]]) },
  };
}

test("dense periodic roots keep rendering and huge indices cannot freeze enumeration", () => {
  for (const center of [0, 1e18]) {
    const built = build2D(scene({ periodic_lines: [{ axis: "x", offset: 0, spacing: 0.01 }] }, center), []);
    expect(built.layers).toHaveLength(1);
    expect(built.layers[0].kind).toBe("periodic");
  }
  const ordinary = build2D(scene({ periodic_lines: [{ axis: "y", offset: 0, spacing: 2 }] }), []);
  expect(ordinary.layers[0].kind).toBe("line");
  if (ordinary.layers[0].kind === "line") expect(ordinary.layers[0].paths).toHaveLength(11);
});

test("shaded triangles retain small widths far from the origin until GPU rebasing", () => {
  const c = 1e12;
  const built = build2D(scene({ inequality_mesh: [[{ x: c, y: c }, { x: c + 1, y: c }, { x: c, y: c + 1 }]] }, c), []);
  const fill = built.layers[0];
  expect(fill.kind).toBe("fill");
  if (fill.kind === "fill") {
    expect(fill.triangles[2] - fill.triangles[0]).toBe(1);
    expect(fill.triangles[5] - fill.triangles[1]).toBe(1);
    expect(new Float32Array(Array.from(fill.triangles, v => v - c))).toEqual(new Float32Array([0, 0, 1, 0, 0, 1]));
  }
});

test("periodic phases follow both axes, panning and device scale", () => {
  const layer = { kind: "periodic" as const, axis: "x" as const, offset: 0.25, spacing: 2, color: [0, 0, 0] as [number, number, number], alpha: 1, width: 2.5, dash: "solid" as const };
  const t = { cx: 10.75, cy: -3, sx: 10, sy: 20, width: 800, height: 600, dpr: 2 };
  expect(periodicPattern(layer, t)).toEqual({ period: 40, phase: 10 });
  expect(periodicPattern({ ...layer, axis: "y" }, t)).toEqual({ period: 80, phase: -50 });
});

test("sampling checks the view against the result finishing now and both zoom axes", () => {
  const old = { x_min: -15, x_max: 15, y_min: -15, y_max: 15 };
  const pending = { ...old, x_min: -25, x_max: 5 };
  const latest = { xMin: -7, xMax: 12, yMin: -10, yMax: 10 };
  expect(needsSampling(latest, old)).toBe(false);
  expect(needsSampling(latest, pending)).toBe(true);
  // Resample once half the margin is used, before a pan can expose blank edges.
  expect(needsSampling({ xMin: -5, xMax: 15, yMin: -10, yMax: 10 }, old)).toBe(true);
  expect(needsSampling({ xMin: -10, xMax: 10, yMin: -2, yMax: 2 }, old)).toBe(true);
  expect(needsSampling({ xMin: -10, xMax: 10, yMin: -10, yMax: 10 }, old)).toBe(false);
});

test("surfaceGeometry keeps the engine's exact vertex normals", async () => {
  const { surfaceMesh: surfaceGeometry } = await import("../../src/engine/mesh");
  const v = (x: number, y: number, z: number) => ({ x, y, z });
  const n = [v(0, 0, 1), v(0, 0.6, 0.8), v(1, 0, 0)] as [ReturnType<typeof v>, ReturnType<typeof v>, ReturnType<typeof v>];
  const { normals } = surfaceGeometry([{ vertices: [v(0, 0, 0), v(1, 0, 0), v(0, 1, 0)], normals: n }]);
  expect(Array.from(normals).map((x) => Math.round(x * 10) / 10)).toEqual([0, 0, 1, 0, 0.6, 0.8, 1, 0, 0].map((x) => Math.round(x * 10) / 10));
});

test("smoothed normals never cancel on vertical walls or one-sided surfaces", async () => {
  const { surfaceMesh } = await import("../../src/engine/mesh");
  // A Möbius strip on the engine's (u, v) grid: vertical at u = π, one-sided at the seam.
  const n = 64, at = (i: number, j: number) => {
    const u = (2 * Math.PI * i) / n, v = -1.2 + (2.4 * j) / n, r = 3 + v * Math.cos(u / 2);
    return { x: r * Math.cos(u), y: r * Math.sin(u), z: v * Math.sin(u / 2) };
  };
  const tris = [];
  for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) {
    const [a, b, c, d] = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
    tris.push({ vertices: [a, b, c] }, { vertices: [a, c, d] });
  }
  // The engine's meshes can mix windings: flip every third triangle.
  tris.forEach((t, k) => { if (k % 3 === 0) t.vertices = [t.vertices[0], t.vertices[2], t.vertices[1]]; });
  const { normals } = surfaceMesh(tris as never);
  let worst = 1;
  tris.forEach((t, k) => {
    const [a, b, c] = t.vertices;
    const ux = b.x - a.x, uy = b.y - a.y, uz = b.z - a.z, vx = c.x - a.x, vy = c.y - a.y, vz = c.z - a.z;
    const f = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx], l = Math.hypot(...f);
    for (let j = 0; j < 3; j++) {
      const o = k * 9 + j * 3;
      worst = Math.min(worst, Math.abs(normals[o] * f[0] + normals[o + 1] * f[1] + normals[o + 2] * f[2]) / l);
    }
  });
  // A smooth surface on a 64-cell grid turns a few degrees per cell; a cancelled normal
  // points across the face instead (the crease drawn on the strip's vertical side).
  expect(worst).toBeGreaterThan(0.9);
});
