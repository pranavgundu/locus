import { beforeAll, expect, test } from "bun:test";
import { buildDocument } from "../src/engine/document";
import { expression } from "../src/state/model";
import init, { engine } from "../src/wasm/locus_wasm.js";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});
const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));
const scene = (sources: string[]) => {
  const rows = sources.map((s, i) => ({ ...expression(s, "oxblood"), id: String(i) }));
  const document = buildDocument(rows);
  return call({ operation: "scene", latex: true, document: { expressions: document.expressions },
    viewport: { x_min: -3, x_max: 5, y_min: -5, y_max: 20 },
    options: { samples: 81, contour_resolution: 16, discontinuity_threshold: 8 } });
};

/** Proven-affine curves are two vertices spanning the viewport; anything else is densely sampled. */
const expectSampled = (vertices: { x: number; y: number }[], affine: boolean) => {
  if (!affine) return expect(vertices.length).toBeGreaterThan(10);
  expect(vertices).toHaveLength(2);
  const [a, b] = vertices;
  for (const { x, y } of [a, b]) expect(Math.abs(x + 3) < 1e-9 || Math.abs(x - 5) < 1e-9 || Math.abs(y + 5) < 1e-9 || Math.abs(y - 20) < 1e-9).toBe(true);
};

test("typed named differentials and nested derivatives survive document building and WASM", () => {
  for (const derivative of [String.raw`\frac{df}{dx}`, String.raw`\frac{d}{dx}\left(f'\left(x\right)\right)`]) {
    const r = scene(["f(x)=x^3", derivative]).rows[1];
    const affine = derivative.includes("f'");
    expect(r.error).toBeNull();
    expect(r.missing).toEqual([]);
    // f''(x)=6x is a proven line, drawn with two clipped vertices; 3x^2 is sampled.
    expectSampled(r.graph.segments.flat(), affine);
    for (const { x, y } of r.graph.segments.flat()) expect(y).toBeCloseTo(affine ? 6 * x : 3 * x * x, 7);
  }
});

test("dy/dx resolves an explicit dependent y definition and updates with edits", () => {
  for (const power of [2, 3, 4]) {
    const r = scene([`y=x^${power}`, String.raw`\frac{dy}{dx}`]).rows[1];
    expect(r.error).toBeNull();
    expect(r.missing).toEqual([]);
    expectSampled(r.graph.segments.flat(), power === 2);
    for (const { x, y } of r.graph.segments.flat()) expect(y).toBeCloseTo(power * x ** (power - 1), 7);
  }
});

test("continuous and named distributions graph once; discrete PMFs are points, not spurious connecting curves", () => {
  for (const name of ["normaldist", "uniformdist", "tdist", "chisqdist", "binomialdist", "poissondist", "geodist", "discretedist"]) {
    const parameters: Record<string, string> = { normaldist: "0,1", uniformdist: "0,1", tdist: "10", chisqdist: "10", binomialdist: "10,0.3", poissondist: "5", geodist: "0.7", discretedist: "[0.5,1.5,1.5]" };
    const latex = String.raw`\operatorname{${name}}\left(${parameters[name]}\right)`;
    const discrete = ["binomialdist", "poissondist", "geodist", "discretedist"].includes(name);
    for (const source of [latex, `D=${latex}`]) {
      const result = scene([source]);
      expect(result.rows.every((r: any) => !r.error), source).toBe(true);
      const graphs = result.rows.map((r: any) => r.graph).filter((g: any) => g && (g.segments.length || g.points.length));
      expect(graphs, source).toHaveLength(1);
      const g = graphs[0];
      if (discrete) {
        expect(g.segments).toEqual([]);
        expect(g.points.length).toBeGreaterThan(0);
        if (name === "discretedist") expect(g.points).toEqual([{ x: 0.5, y: 1 / 3 }, { x: 1.5, y: 2 / 3 }]);
        else expect(g.points.every((p: any) => Number.isInteger(p.x))).toBe(true);
      } else expect(g.segments.flat().length).toBeGreaterThan(10);
    }
  }
});

test("discrete CDF intervals include atoms at both endpoints and preserve noninteger supports", () => {
  for (const [source, expected] of [
    ["binomialdist(4,0.5).cdf(1,2)", 0.625], ["binomialdist(4,0.5).cdf(2,2)", 0.375],
    ["binomialdist(4,0.5).cdf(1.1,1.9)", 0], ["discretedist([0.5,1.5]).pdf(0.5)", 0.5],
    ["discretedist([0.5,1.5]).pdf(1)", 0], ["discretedist([0.5,1.5]).cdf(0.5,1.5)", 1],
    ["zproptest(45,80,40,80).null(0.1).p", 0.6339280000035957],
  ] as const) {
    expect(call({ operation: "evaluate", source }).value, source).toBeCloseTo(expected, 10);
  }
});

test("inference summary/list forms agree and reject invalid counts and standard deviations", () => {
  for (const [left, right] of [
    ["ttest([1,2,3])", "ttest(3,2,1)"], ["ztest([1,2,3],0.5)", "ztest(3,2,0.5)"],
    ["ttest([1,2,3],[4,5,6])", "ttest(3,2,1,3,5,1)"], ["ztest([1,2,3],1,[4,5,6],2)", "ztest(3,2,1,3,5,2)"],
  ]) {
    for (const property of ["estimate", "stderr", "p", "score", "conf(0.95).lower", "conf(0.95).upper"]) {
      expect(call({ operation: "evaluate", source: `${left}.${property}` }).value).toBeCloseTo(call({ operation: "evaluate", source: `${right}.${property}` }).value, 9);
    }
  }
  for (const source of ["ttest(1,2,1)", "ttest(3.5,2,1)", "ttest(3,2,-1)", "ztest(0,2,1)", "zproptest(81,80,1,80)", "zproptest(1.5,80,1,80)"]) {
    expect(() => call({ operation: "evaluate", source }), source).toThrow();
  }
});

test("distribution method equations do not create phantom named-distribution rows", () => {
  const result = scene([String.raw`y=\operatorname{normaldist}\left(0,1\right).\operatorname{pdf}\left(x\right)`,
    String.raw`a=\operatorname{normaldist}\left(0,1\right).\operatorname{cdf}\left(0\right)`]);
  expect(result.rows).toHaveLength(2);
  expect(result.rows.every((r: any) => !r.error)).toBe(true);
  expect(result.rows[0].graph.segments.flat().length).toBeGreaterThan(10);
  expect(result.rows[1].value.value).toBe(0.5);
});

test("a broken calculus row cannot erase working regression, statistics, or graph rows", () => {
  const result = scene(["f(x)=x^3", String.raw`\frac{d}{dx}`, "x_1=[1,2,3]", "y_1=[3,5,7]",
    String.raw`y_1\sim mx_1+b`, String.raw`\operatorname{mean}\left(y_1\right)`, "y=x^2"]);
  expect(result.rows[1].error).not.toBeNull();
  expect(result.rows[4].regression.r_squared).toBeCloseTo(1, 9);
  expect(result.rows[5].value.value).toBe(5);
  expect(result.rows[6].graph.segments.flat().length).toBeGreaterThan(10);
});
