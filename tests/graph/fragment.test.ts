import { expect, test } from "bun:test";
import { fillFragment, implicitFragment, renameProgram } from "../../src/graph/shaders/implicit";
import { shaderSpecKey } from "../../src/graph/shaders";
import type { ShaderProgram } from "../../src/graph/shaders";
import { build2D } from "../../src/graph/layers";
import type { SceneResult } from "../../src/engine/scene";
import type { GraphOutput } from "../../src/lib/types";

const program = (body: string, extra = ""): ShaderProgram => ({
  version: 1, inputs: 2, nodes: 1, phases: [],
  prelude: `struct LsSample { float v; vec3 d; bool ok; };\nLsSample ls_make(float v, vec3 d, bool ok) { return LsSample(v,d,ok); }\n${extra}`,
  function: `LsSample locus_eval(vec3 p) {\n  LsSample n0 = ls_make(${body},vec3(0.0),true);\n  return n0;\n}\n`,
});
const field = { ...program("p.x"), function: "LsSample locus_eval_local(vec3 delta) {\n vec3 p=ls_center+delta;\n return ls_make(p.x,vec3(1,0,0),true);\n}\n", prelude: program("0").prelude + "uniform vec3 ls_center;\n" };

test("an unrestricted, non-polar field produces the same shader text as before", () => {
  const text = implicitFragment(field);
  expect(text).not.toContain("m_");
  expect(text).not.toContain("crossesSeam");
  expect(implicitFragment(field, {})).toBe(text);
  expect(implicitFragment(field, { mask: undefined, polar: false })).toBe(text);
});
test("a mask is spliced under renamed identifiers and tested where the root is", () => {
  const text = implicitFragment(field, { mask: program("p.y") });
  expect(text).toContain("struct m_LsSample");
  expect(text).toContain("m_LsSample m_locus_eval(vec3 p)");
  expect(text).toContain("m_ls_make(");
  expect(text).toContain("!(m.ok && m.v!=0.0)");
  // The main program keeps its own names.
  expect(text).toContain("struct LsSample");
  expect(text).toContain("LsSample locus_eval_local(vec3 delta)");
});
test("renaming leaves local names alone and renames every global", () => {
  const renamed = renameProgram(program("p.y"), "m_");
  expect(renamed).not.toMatch(/(^|[^_a-zA-Z])(LsSample|ls_make|locus_eval)\b/);
  expect(renamed).toContain("n0");
});
test("the polar seam guard is emitted only for polar fields", () => {
  expect(implicitFragment(field, { polar: true })).toContain("crossesSeam(pixel,candidate)");
  expect(implicitFragment(field)).not.toContain("crossesSeam");
});
test("the fill fragment evaluates the predicate in graph coordinates", () => {
  const text = fillFragment(program("p.x"));
  expect(text).toContain("locus_eval(vec3(u_center+pixel/u_scale,0.0))");
  expect(text).toContain("s.ok && s.v!=0.0");
});
test("cache keys separate pass, polarity and mask text", () => {
  const a = program("p.x"), mask1 = program("p.y"), mask2 = program("p.y+1");
  const keys = [
    shaderSpecKey({ shader: a }),
    shaderSpecKey({ shader: a, pass: "stroke" }),
    shaderSpecKey({ shader: a, pass: "fill" }),
    shaderSpecKey({ shader: a, polar: true }),
    shaderSpecKey({ shader: a, mask: mask1 }),
    shaderSpecKey({ shader: a, mask: mask2 }),
  ];
  expect(keys[0]).toBe(keys[1]);
  expect(new Set(keys).size).toBe(5);
});

function scene(patch: Partial<GraphOutput>): SceneResult {
  const graph: GraphOutput = { id: "g", segments: [], contours: [], styled_contours: [], points: [], inequality_mesh: [], polygon_mesh: [], polygons: [], connected_paths: [], boundary_style: null, data_plot: null, ...patch };
  return { mode: "2d", seq: 1, bounds: { x_min: -2, x_max: 2, y_min: -2, y_max: 2 },
    rows: new Map([["g", { id: "g", graph, error: null, value: null, missing: [] }]]),
    doc: { expressions: [], shades: [], colors: {}, regressions: {}, styles: new Map([["g", { owner: "g", color: "#123456", hidden: false, lineStyle: "solid", lineWidth: 2.5, opacity: 1 }]]) } };
}
const tri: GraphOutput["inequality_mesh"] = [[{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 0, y: 1 }]];

test("layers carry the mask and polar flags; plain payloads are unchanged", () => {
  const plain = build2D(scene({ implicit_shader: { kind: "expression", program: field } }), []).layers;
  expect(plain).toHaveLength(1);
  expect("mask" in plain[0]).toBe(false);
  const masked = build2D(scene({ implicit_shader: { kind: "expression", program: field, mask: program("p.y"), polar: true } }), []).layers;
  expect(masked[0]).toMatchObject({ kind: "implicit", polar: true });
  expect((masked[0] as { mask?: unknown }).mask).toBeDefined();
});
test("a fill becomes a fill pass, then one stroke per boundary, after the preview", () => {
  const layers = build2D(scene({
    inequality_mesh: tri,
    implicit_shader: { kind: "fill", predicate: program("p.x"), boundaries: [{ program: field }, { program: field, style: "dashed" }] },
  }), []).layers;
  expect(layers.map((l) => l.kind === "implicit" ? (l.pass ?? "stroke") : l.kind)).toEqual(["fill", "fill", "stroke", "stroke"]);
  expect(layers[0]).toMatchObject({ kind: "fill", fallbackFor: "g" });
  expect(layers[1]).toMatchObject({ kind: "implicit", pass: "fill" });
});
