import { beforeAll, expect, test } from "bun:test";
import init, { engine } from "../src/wasm/locus_wasm.js";
import { polarTemplate, type PolarTemplate } from "../src/lib/polar-templates";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});
const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));
const viewport = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
const options = { samples: 128, discontinuity_threshold: 8, contour_resolution: 16 };

test("polar calculus round trips through WASM in both angle modes", () => {
  for (const [angle_mode, turn] of [["radians", "2pi"], ["degrees", "360"]]) {
    const value = (source: string) => call({ operation: "evaluate", source, context: { angle_mode } }).value;
    expect(value(`arclength(polar(2,2t),t,0,(${turn})/2)`)).toBeCloseTo(4 * Math.PI, 8);
    const p = value(`polar(2,(${turn})/4)`);
    expect(p[0]).toBeCloseTo(0, 8); expect(p[1]).toBeCloseTo(2, 8);
  }
});

/** A template with its integral bounds and then each blank filled in order. */
const fill = (name: PolarTemplate, mode: "radians" | "degrees", bounds: [string, string] | null, blanks: string[]) => {
  let latex = polarTemplate(name, mode);
  if (bounds) latex = latex.replace("\\int_{}^{}", `\\int_{${bounds[0]}}^{${bounds[1]}}`);
  for (const blank of blanks) latex = latex.replace("\\left(\\right)", `\\left(${blank}\\right)`);
  expect(latex).not.toContain("\\left(\\right)");
  return latex;
};

test("polar formula templates evaluate correctly in both angle modes", () => {
  for (const [angle_mode, turn, eighth] of [["radians", "2\\pi", "\\frac{\\pi}{4}"], ["degrees", "360", "45"]] as const) {
    const value = (latex: string) => {
      const row = call({ operation: "scene", latex: true, viewport, options,
        document: { angle_mode, expressions: [{ id: "R", source: "R\\left(\\theta\\right)=1+\\cos\\theta" }, { id: "v", source: latex }] } }).rows[1];
      expect(row.error).toBeNull();
      return row.value.value;
    };
    const R = "R\\left(\\theta\\right)";
    expect(value(fill("polararea", angle_mode, ["0", turn], [R]))).toBeCloseTo(1.5 * Math.PI, 8);
    expect(value(fill("polararea", angle_mode, [turn, "0"], ["2"]))).toBeCloseTo(-4 * Math.PI, 8);
    expect(value(fill("polararclength", angle_mode, ["0", turn], ["2", "2"]))).toBeCloseTo(4 * Math.PI, 8);
    expect(value(fill("polararclength", angle_mode, ["0", turn], [R, R]))).toBeCloseTo(8, 6);
    expect(value(fill("polarslope", angle_mode, null, ["2", "2", eighth]))).toBeCloseTo(-1, 8);
  }
});

test("polar declarations draw polar curves; plain definitions stay Cartesian", () => {
  const rows = call({ operation: "scene", latex: true, viewport, options, document: { expressions: [
    { id: "p", source: "\\operatorname{polar}\\left(R\\left(\\theta\\right)\\right)=\\sin\\left(\\theta\\right)" },
    { id: "f", source: "F\\left(\\theta\\right)=\\sin\\left(\\theta\\right)" },
  ] } }).rows;
  const vertices = (row: any) => row.graph.segments.flat() as { x: number; y: number }[];
  for (const { x, y } of vertices(rows[0])) expect(x * x + (y - 0.5) ** 2).toBeCloseTo(0.25, 6);
  const wave = vertices(rows[1]);
  expect(Math.min(...wave.map(p => p.x))).toBeLessThan(-4);
  for (const { x, y } of wave) expect(y).toBeCloseTo(Math.sin(x), 6);
});

test("named paths retain restrictions, local scopes, and changing bounds in browser scenes", () => {
  for (const end of [2, 3]) {
    const document = { expressions: [
      { id: "b", source: `b=${end}` },
      { id: "P", source: "P(s)=(integral(s*t,t,0,1),s){s>1}" },
      { id: "curve", source: "P(t) for 1<t<=b" },
      { id: "polar", source: "r=2 for 0<=theta<=pi" },
    ] };
    // Continuous domains intentionally use the full scene path in workers.
    expect(call({ operation: "prepare_scene", document }).fallback).toBe(true);
    const result = call({ operation: "scene", document, viewport, options });
    const row = result.rows[2];
    expect(row.error).toBeNull();
    const points = row.graph.segments.flat();
    expect(points.length).toBeGreaterThan(5);
    for (const p of points) {
      expect(p.y).toBeGreaterThan(1); expect(p.y).toBeLessThanOrEqual(end);
      expect(2 * p.x).toBeCloseTo(p.y, 8);
    }
    expect(points.at(-1).y).toBeCloseTo(end, 8);
    const polar = result.rows[3];
    expect(polar.error).toBeNull();
    expect(polar.graph.segments.flat().some((p: any) => p.x < -1.99)).toBe(true);
    expect(polar.graph.segments.flat().every((p: any) => p.y >= -1e-8)).toBe(true);
  }
});

test("LaTeX point derivatives and scalar curve results remain usable in scenes", () => {
  const document = { expressions: [
    { id: "p", source: String.raw`P\left(t\right)=\left(t^2,t^3\right)` },
    { id: "s", source: String.raw`\operatorname{parametricslope}\left(P\left(t\right),t\right)\operatorname{with}t=2` },
    { id: "a", source: String.raw`\operatorname{parametricarea}\left(P\left(q\right),q,0,1\right)` },
    { id: "v", source: String.raw`P'\left(2\right)` },
    { id: "r", source: String.raw`r=1+\cos\theta` },
    { id: "dr", source: String.raw`\frac{dr}{d\theta}\operatorname{with}\theta=0` },
  ] };
  const result = call({ operation: "scene", latex: true, document, viewport, options });
  for (const row of result.rows) expect(row.error, row.id).toBeNull();
  expect(result.rows[1].value.value).toBeCloseTo(3, 8);
  expect(result.rows[2].value.value).toBeCloseTo(0.4, 8);
  expect(result.rows[2].missing).toEqual([]);
  expect(result.rows[3].value.value).toEqual([4, 12]);
  expect(result.rows[5].value.value).toBeCloseTo(0, 8);
});
