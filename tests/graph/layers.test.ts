import { expect, test } from "bun:test";
import { build2D } from "../../src/graph/layers";
import { CurveIndex } from "../../src/graph/curves";
import type { SceneResult } from "../../src/engine/scene";
import type { GraphOutput } from "../../src/lib/types";

function scene(patch: Partial<GraphOutput> = {}): SceneResult {
  const graph: GraphOutput = { id: "g", segments: [], contours: [], styled_contours: [], points: [], inequality_mesh: [], polygon_mesh: [], polygons: [], connected_paths: [], boundary_style: null, data_plot: null, ...patch };
  return { mode: "2d", seq: 1, bounds: { x_min: -2, x_max: 2, y_min: -2, y_max: 2 },
    rows: new Map([["g", { id: "g", graph, error: null, value: null, missing: [] }]]),
    doc: { expressions: [], shades: [], colors: {}, regressions: {}, styles: new Map([["g", { owner: "g", color: "#123456", hidden: false, lineStyle: "solid", lineWidth: 2.5, opacity: 1 }]]) },
  };
}
const triangle = [{ x: -1, y: -1 }, { x: 1, y: -1 }, { x: 0, y: 1 }];
const hit = (result: SceneResult, p = { x: -0.5, y: 0 }) => {
  const built = build2D(result, []);
  return new CurveIndex(built.pick.curves, result.bounds).nearest(p, 100, 100, 5);
};

test("the closing edge of a displayed closed path is pickable", () => {
  const result = scene({ connected_paths: [{ points: triangle, closed: true, style: "solid" }] });
  expect(hit(result)?.owner).toBe("g");
});
test("polygon edges are pickable, including the closing edge", () => {
  const result = scene({ polygons: [{ vertices: triangle }] });
  expect(hit(result)?.owner).toBe("g");
  expect(hit(result, { x: 0, y: -1 })?.owner).toBe("g");
});
test("styled implicit contours stay pickable", () => {
  const result = scene({ styled_contours: [{ points: [{ x: -1, y: 0 }, { x: 1, y: 0 }], style: "dashed" }] });
  expect(hit(result, { x: 0, y: 0 })?.owner).toBe("g");
});
test("hidden graphs produce neither layers nor picking targets", () => {
  const result = scene({ segments: [triangle], points: triangle });
  result.doc.styles.get("g")!.hidden = true;
  const built = build2D(result, []);
  expect(built.layers).toHaveLength(0); expect(built.pick.curves).toHaveLength(0); expect(built.pick.points).toHaveLength(0);
});
for (const hidden of [false, true]) test(`probability shading respects its owning row's visibility: hidden=${hidden}`, () => {
  const result = scene({ segments: [[{ x: -1, y: 0.5 }, { x: 1, y: 0.5 }]] });
  result.doc.styles.set("cdf", { ...result.doc.styles.get("g")!, owner: "cdf", hidden });
  result.doc.shades = [{ pdf: "g", lo: -0.5, hi: 0.5, owner: "cdf", color: "#123456" }];
  const built = build2D(result, []);
  expect(built.layers.filter(l => l.kind === "fill").length).toBe(hidden ? 0 : 1);
});
test("probability shading is clipped to its interval and never crosses a path break", () => {
  const result = scene({ segments: [[{ x: -1, y: 1 }, { x: -0.1, y: 1 }], [{ x: 0.1, y: 1 }, { x: 1, y: 1 }]] });
  result.doc.shades = [{ pdf: "g", lo: -0.5, hi: 0.5, owner: "cdf", color: "#123456" }];
  const fills = build2D(result, []).layers.filter(l => l.kind === "fill");
  expect(fills).toHaveLength(1);
  if (fills[0].kind !== "fill") throw new Error("Expected fill");
  const xs = [...fills[0].triangles].filter((_, i) => i % 2 === 0);
  expect(xs.every(x => x >= -0.5 && x <= 0.5)).toBe(true);
  expect(xs.every(x => Math.abs(x) >= 0.1 - 1e-12)).toBe(true);
});
test("shader curves are picked exactly, never from their coarse preview contours", () => {
  const preview = [{ x: -1, y: 0 }, { x: 1, y: 0 }];
  const result = scene({ contours: [preview], implicit_shader: { kind: "expression", program: {} as never } });
  const built = build2D(result, []);
  expect(built.pick.curves).toHaveLength(0);
  expect(built.pick.exact).toEqual([{ id: "g", owner: "g" }]);
  result.doc.styles.get("g")!.hidden = true;
  expect(build2D(result, []).pick.exact).toHaveLength(0);
});

const field = [{ start: { x: 0, y: 0 }, end: { x: 0.5, y: 0.2 }, magnitude: 0.54 }, { start: { x: 1, y: 1 }, end: { x: 1.4, y: 1.1 }, magnitude: 0.41 }];
const withField = (hideLines = false, lineStyle: "solid" | "dashed" = "solid", lineWidth = 2.5) => {
  const result = scene({ field_segments: field });
  Object.assign(result.doc.styles.get("g")!, { hideLines, lineStyle, lineWidth });
  return build2D(result, []);
};
test("vector arrows are not picking targets", () => {
  expect(withField().pick.curves).toHaveLength(0);
});
test("arrows ignore hide-lines and the dash style, and follow the thickness", () => {
  const hidden = withField(true, "dashed");
  expect(hidden.layers.length).toBeGreaterThan(0);
  for (const layer of hidden.layers) {
    expect(layer.kind).toBe("line");
    if (layer.kind === "line") expect(layer.dash).toBe("solid");
  }
  const width = (b: ReturnType<typeof withField>) => b.layers.map((l) => (l.kind === "line" ? l.width : 0))[0];
  expect(width(withField(false, "solid", 2.5))).toBeCloseTo(1.4);
  expect(width(withField(false, "solid", 5))).toBeCloseTo(2.8);
});
test("distribution shading follows its bounds on log axes", () => {
  // A density sampled from x = 0.1 to 1000, in view coordinates.
  const result = scene({ segments: [[{ x: -1, y: -2 }, { x: 0, y: -1 }, { x: 1, y: -1 }, { x: 2, y: -2 }, { x: 3, y: -3 }]] });
  result.rows.get("g")!.graph!.id = "g";
  result.doc.shades = [{ pdf: "g", lo: 1, hi: 100, owner: "c", color: "#123456" }];
  const fill = build2D(result, [], 1, { x: true, y: true }).layers[0];
  if (fill.kind !== "fill") throw new Error("no shading");
  const xs = [...fill.triangles].filter((_, i) => i % 2 === 0), ys = [...fill.triangles].filter((_, i) => i % 2 === 1);
  expect([Math.min(...xs), Math.max(...xs)]).toEqual([0, 2]);
  expect(Math.min(...ys)).toBe(result.bounds.y_min);
});

test("a curve in more pieces than a call can take arguments is still drawn", () => {
  const segments = Array.from({ length: 300_000 }, () => [{ x: 0, y: 0 }, { x: 1, y: 1 }]);
  const result = scene({ segments });
  for (let i = 0; i < 2; i++) expect(build2D(result, []).pick.curves[0].paths).toHaveLength(300_000);
});
test("a strict inequality's boundary is dashed, or dotted when the row asks for dots", () => {
  for (const [lineStyle, dash] of [["solid", "dashed"], ["dashed", "dashed"], ["dotted", "dotted"]] as const) {
    const result = scene({ contours: [[{ x: -1, y: 0 }, { x: 1, y: 0 }]], boundary_style: "dashed" });
    result.doc.styles.get("g")!.lineStyle = lineStyle;
    expect(build2D(result, []).layers[0]).toMatchObject({ kind: "line", dash });
  }
});
