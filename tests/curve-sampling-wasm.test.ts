import { beforeAll, expect, test } from "bun:test";
import init, { engine } from "../src/wasm/locus_wasm.js";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});
const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));
const view = { x_min: -1, x_max: 1, y_min: -1, y_max: 1 };
const options = { samples: 64, discontinuity_threshold: 8, contour_resolution: 32 };
const graph = (kind: unknown, viewport = view, settings = {}) => call({ operation: "graph", expressions: [{ id: "g", kind }], viewport, options, ...settings })[0];

test("parametric and polar samplers recover narrow domains between undefined samples", () => {
  const result = graph({ type: "parametric", x_expression: "t", y_expression: "sqrt(0.000001-(t-0.12345)^2)", parameter: "t", start: 0, end: 1 });
  expect(result.quality).toBe("complete");
  const points = result.segments.flat();
  expect(points.length).toBeGreaterThan(3);
  expect(points.some((p: any) => p.y > 0.0009)).toBe(true);
  expect(Math.min(...points.map((p: any) => p.x))).toBeCloseTo(0.12245, 6);
  expect(Math.max(...points.map((p: any) => p.x))).toBeCloseTo(0.12445, 6);
  for (const angle_mode of ["radians", "degrees"]) {
    const polar = graph({ type: "polar", expression: "sqrt(0.000001-(theta-0.12345)^2)", parameter: "theta", start: 0, end: 1 }, view, { context: { angle_mode } });
    expect(polar.quality).toBe("complete");
    expect(polar.segments.flat().some((p: any) => Math.hypot(p.x, p.y) > 0.0009)).toBe(true);
  }
});

test("offscreen probes do not discard a parametric minimum or a narrow polar branch", () => {
  const bounds = { x_min: -5e8, x_max: 5e8, y_min: -5e8, y_max: 5e8 };
  const parametric = call({ operation: "graph", expressions: [{ id: "p", kind: { type: "parametric", x_expression: "t", y_expression: "(t-50000)^2", parameter: "t", start: -5e8, end: 5e8 } }], viewport: bounds, options: { ...options, samples: 6000 } })[0];
  expect(parametric.quality).toBe("complete");
  expect(parametric.segments.flat().some((p: any) => p.y < 1e5)).toBe(true);
  const polar = graph({ type: "polar", expression: "100000000*(theta-0.12345)^2", parameter: "theta", start: 0, end: 1 });
  expect(polar.quality).toBe("complete");
  expect(polar.segments.flat().some((p: any) => Math.hypot(p.x, p.y) < 0.001)).toBe(true);
});

test("parametric poles and domain holes remain disconnected, without truncating valid edges", () => {
  const c = 0.12345;
  const pole = graph({ type: "parametric", x_expression: "t", y_expression: `1/(t-${c})`, parameter: "t", start: -1, end: 1 });
  for (const path of pole.segments) for (let i = 1; i < path.length; i++) expect((path[i - 1].x - c) * (path[i].x - c)).toBeGreaterThanOrEqual(0);
  const domain = graph({ type: "parametric", x_expression: "sqrt(t)", y_expression: "t", parameter: "t", start: -1, end: 1 });
  expect(domain.quality).toBe("complete");
  expect(domain.segments.flat().some((p: any) => p.x < 1e-5 && p.y >= 0)).toBe(true);
  const restricted = graph({ type: "parametric", x_expression: "t{t>0}", y_expression: "t^2", parameter: "t", start: -1, end: 1 });
  expect(restricted.quality).toBe("complete");
  expect(restricted.segments.flat().some((p: any) => p.x > 0.99)).toBe(true);
});

test("step functions do not connect jumps or request endless refinement", () => {
  for (const source of ["y=floor(x)", "y=ceil(x)", "y=sign(x)", "y={x<0:-1,1}"]) {
    const result = call({ operation: "scene", document: { expressions: [{ id: "step", source }] },
      viewport: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 }, options: { ...options, samples: 2400 } });
    const row = result.rows[0];
    expect(row.error, source).toBeNull();
    expect(row.graph.quality, source).toBe("complete");
    expect(row.graph.segments.length, source).toBeGreaterThan(1);
    for (const path of row.graph.segments) for (let i = 1; i < path.length; i++) {
      expect(Math.abs(path[i].y - path[i - 1].y), source).toBeLessThan(0.001);
    }
  }
});

test("bare numeric calculations are not sampled as horizontal lines", () => {
  const result = call({ operation: "scene", document: { expressions: [{ id: "number", source: "2+2" }, { id: "line", source: "y=4" }] }, viewport: view });
  expect(result.rows[0].value.value).toBe(4);
  expect(result.rows[0].graph).toBeNull();
  expect(result.rows[1].graph.segments.length).toBeGreaterThan(0);
});

test("hidden geometry is not sampled, but its definitions and dependent rows remain available", () => {
  const document = { hidden_graphs: ["f", "heavy"], expressions: [
    { id: "f", source: "f(x)=x^2" }, { id: "heavy", source: "sin(x)+sin(y)=sin(x*y)" },
    { id: "visible", source: "y=f(x)+1" }, { id: "value", source: "f(3)" },
  ] };
  const prepared = call({ operation: "prepare_scene", document });
  expect(prepared.graphs.map((g: any) => g.id)).toEqual(["visible"]);
  const result = call({ operation: "scene", document, viewport: view, options });
  expect(result.rows[0].graph).toBeNull();
  expect(result.rows[1].graph).toBeNull();
  expect(result.rows[2].graph.segments.length).toBeGreaterThan(0);
  expect(result.rows[3].value.value).toBe(9);
  const continuous = call({ operation: "scene", document: { hidden_graphs: ["p"], expressions: [{ id: "p", source: "(cos(t),sin(t)) for 0<=t<=6.28" }] }, viewport: view });
  expect(continuous.rows[0].graph).toBeNull();
});
