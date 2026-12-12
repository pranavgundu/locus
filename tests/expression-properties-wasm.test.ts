import { beforeAll, expect, test } from "bun:test";
import init, { engine } from "../src/wasm/locus_wasm.js";
import { buildDocument } from "../src/engine/document";
import { expression } from "../src/state/model";
import { SliderPlayback } from "../src/state/slider-playback";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});
const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));
const viewport = { x_min: -0.9, x_max: 0.9, y_min: -3, y_max: 3 };
const sumLatex = String.raw`\sum_{n=1}^{a}\frac{x^{n}}{n}\cdot\left(-1\right)^{\left(n+1\right)}`;
const series = (x: number, a: number) => {
  let result = 0;
  for (let n = 1; n <= Math.floor(a); n++) result += x ** n / n * (-1) ** (n + 1);
  return result;
};
const close = (actual: number, expected: number, tolerance = 1e-9) => {
  expect(Number.isFinite(actual)).toBe(true);
  expect(Math.abs(actual - expected)).toBeLessThanOrEqual(tolerance * Math.max(1, Math.abs(expected)));
};

for (const angle_mode of ["radians", "degrees"]) for (const a of [-2, 0, 0.9, 1, 1.9, 2, 2.9, 3, 5, 10, 25]) {
  for (const form of ["bare", "equation", "function"] as const) test(`alternating partial sum, ${form}, a=${a}, ${angle_mode}`, () => {
    const rows = [expression(`a=${a}`, "ink", { id: "a" })];
    if (form === "function") rows.push(expression(String.raw`f\left(x\right)=${sumLatex}`, "ink", { id: "f" }));
    rows.push(expression(form === "function" ? String.raw`y=f\left(x\right)` : `${form === "equation" ? "y=" : ""}${sumLatex}`, "ink", { id: "sum" }));
    const doc = buildDocument(rows);
    const scene = call({ operation: "scene", latex: true, document: { expressions: doc.expressions, angle_mode }, viewport, options: { samples: 33, contour_resolution: 16 } });
    const result = scene.rows.find((r: any) => r.id === "sum");
    expect(result.error).toBeNull(); expect(result.missing).toEqual([]);
    const points = result.graph?.segments.flat() ?? [];
    expect(points.length).toBeGreaterThan(10);
    for (const p of points) close(p.y, series(p.x, a));
  });
}

test("the user's sum changes through the actual slider playback and document pipeline", () => {
  const playback = new SliderPlayback();
  let rows = [expression("a=1", "ink", { id: "a", playing: true, slider: { min: 1, max: 10, step: 1 } }), expression(sumLatex, "ink", { id: "sum" })];
  const seen = new Map<number, number>();
  for (let frame = 0; frame < 180; frame++) {
    rows = playback.advance(rows, 1 / 60) as typeof rows;
    const a = Number(rows[0].latex.split("=")[1]);
    if (seen.has(a)) continue;
    const scene = call({ operation: "scene", latex: true, document: { expressions: buildDocument(rows).expressions }, viewport, options: { samples: 33 } });
    const points = scene.rows.find((r: any) => r.id === "sum").graph.segments.flat();
    const p = points.find((p: any) => Math.abs(p.x - 0.45) < 1e-9);
    expect(p).toBeDefined(); close(p.y, series(p.x, a)); seen.set(a, p.y);
  }
  expect(seen.size).toBeGreaterThanOrEqual(5);
  expect(new Set(seen.values()).size).toBe(seen.size);
});

for (const a of [1, 2, 5, 10]) test(`transitive bounds, local index shadowing and undefined-slider suggestions, a=${a}`, () => {
  const document = { expressions: [
    { id: "a", source: `a=${a}` }, { id: "b", source: "b=a+1" }, { id: "n", source: "n=100" },
    { id: "sum", source: String.raw`y=\sum_{n=1}^{b}n x` },
    { id: "missing", source: String.raw`y=\sum_{n=1}^{c}n x` },
    { id: "good", source: "y=x" },
  ] };
  const scene = call({ operation: "scene", latex: true, document, viewport, options: { samples: 17 } });
  const sum = scene.rows.find((r: any) => r.id === "sum");
  expect(sum.error).toBeNull(); expect(sum.missing).toEqual([]);
  for (const p of sum.graph.segments.flat()) close(p.y, p.x * (a + 1) * (a + 2) / 2);
  expect(scene.rows.find((r: any) => r.id === "missing").missing).toEqual(["c"]);
  expect(scene.rows.find((r: any) => r.id === "good").graph.segments.length).toBeGreaterThan(0);
});

for (let power = 0; power <= 6; power++) for (const coefficient of [-2, 0.5, 3]) test(`polynomial integral and derivative agree with independent formulas, power=${power}, a=${coefficient}`, () => {
  for (const x of [-0.8, -0.1, 0, 0.1, 0.8]) {
    const context = { variables: { x: { type: "number", value: x }, a: { type: "number", value: coefficient } } };
    const integral = call({ operation: "evaluate", source: `integral(a*t^${power},t,0,x)`, context });
    expect(integral.type).toBe("number"); close(integral.value, coefficient * x ** (power + 1) / (power + 1));
    const derivative = call({ operation: "evaluate", source: `derivative(a*x^${power + 1},x)`, context });
    expect(derivative.type).toBe("number"); close(derivative.value, coefficient * (power + 1) * x ** power);
  }
});

// All matrix sizes share an independent triple-loop oracle. Inputs have mixed
// signs, zeros and fractions, so ordering and dimension errors cannot hide.
for (let seed = 1; seed <= 64; seed++) test(`matrix multiplication, deterministic case ${seed}`, () => {
  const m = 1 + seed % 6, k = 1 + Math.floor(seed / 3) % 5, n = 1 + Math.floor(seed / 7) % 6;
  const a = Array.from({ length: m }, (_, i) => Array.from({ length: k }, (_, j) => ((seed + i * 7 + j * 3) % 13 - 6) / 2));
  const b = Array.from({ length: k }, (_, i) => Array.from({ length: n }, (_, j) => ((seed * 3 + i * 2 + j * 5) % 11 - 5) / 4));
  const expected = a.map(row => b[0].map((_, j) => row.reduce((sum, v, i) => sum + v * b[i][j], 0)));
  const actual = call({ operation: "matrix", matrix: a, action: { type: "multiply", other: b } });
  expect(actual.length).toBe(m);
  for (let i = 0; i < m; i++) {
    expect(actual[i].length).toBe(n);
    for (let j = 0; j < n; j++) close(actual[i][j], expected[i][j]);
  }
});
