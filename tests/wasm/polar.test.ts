import { expect, test } from "bun:test";
import { polarTemplate, type PolarTemplate } from "../../src/lib/polar";
import { call } from "./engine";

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
