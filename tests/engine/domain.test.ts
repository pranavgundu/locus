import { describe, expect, test } from "bun:test";
import { buildDocument, takesBounds } from "../../src/engine/document";
import { expression, type ParametricDomain } from "../../src/state/model";

const circle = String.raw`\left(\operatorname{cos}\left(t\right),\operatorname{sin}\left(t\right)\right)`;
const source = (latex: string, domain?: ParametricDomain, extra: string[] = []) =>
  buildDocument([...extra.map((l) => expression(l, "ink")), expression(latex, "ink", { domain })]).expressions.at(-1)!.source;

describe("parametric domains", () => {
  test("a bare coordinate pair keeps the engine's default 0 ≤ t ≤ 1", () => {
    expect(source(circle)).toBe(circle);
  });

  test("bounds become the engine's for-declaration in the detected parameter", () => {
    expect(source(circle, { min: "0", max: "2\\pi" })).toBe(String.raw`${circle}\,for\,0\le t\le 2\pi`);
    expect(source(String.raw`\left(u,u^{2}\right)`, { min: "-1", max: "2" })).toBe(String.raw`\left(u,u^{2}\right)\,for\,-1\le u\le 2`);
    expect(source(String.raw`\left(\cos\theta,\sin\theta\right)`, { min: "0", max: "\\pi" })).toContain(String.raw`0\le \theta\le \pi`);
  });

  test("polar and named-path curves take bounds too", () => {
    expect(source(String.raw`\operatorname{polar}\left(1+t,2t\right)`, { min: "0", max: "\\pi" }))
      .toBe(String.raw`\operatorname{polar}\left(1+t,2t\right)\,for\,0\le t\le \pi`);
    expect(source(String.raw`P\left(t\right)`, { min: "-2", max: "3" }, [String.raw`P\left(t\right)=\left(t^{2},t^{3}\right)`]))
      .toBe(String.raw`P\left(t\right)\,for\,-2\le t\le 3`);
    const definition = String.raw`P\left(t\right)=\left(t^{2},t^{3}\right)`;
    expect(source(definition, { min: "0", max: "2" })).toBe(definition);
    expect(takesBounds(definition, "t")).toBe(false);
    expect(takesBounds(String.raw`P\left(t\right)`, "t")).toBe(true);
    expect(takesBounds(String.raw`\left(\cos\theta,\sin\theta\right)`, "theta")).toBe(true);
    expect(source(String.raw`f\left(x\right)=x^{2}`, { min: "0", max: "2" })).toBe(String.raw`f\left(x\right)=x^{2}`);
  });

  test("a parameter multiplied by a letter (at) is still the parameter", () => {
    const lissajous = String.raw`\left(\sin\left(at+\delta\right),\sin\left(bt\right)\right)`;
    expect(source(lissajous, { min: "0", max: "2\\pi" })).toBe(String.raw`${lissajous}\,for\,0\le t\le 2\pi`);
    expect(takesBounds(lissajous, "t")).toBe(true);
    // Subscripted names and operator names are not the parameter.
    expect(takesBounds(String.raw`\left(t_{1},\operatorname{floor}\left(a\right)\right)`, "t")).toBe(false);
  });

  test("a parameter defined elsewhere is skipped, as the engine does", () => {
    expect(source(String.raw`\left(t,u\right)`, { min: "0", max: "5" }, ["t=3"])).toContain(String.raw`0\le u\le 5`);
  });

  test("typed for-declarations and non-pairs are left alone", () => {
    const typed = String.raw`${circle}\,for\,0\le t\le 3`;
    expect(source(typed, { min: "0", max: "9" })).toBe(typed);
    expect(source("y=x^{2}", { min: "0", max: "9" })).toBe("y=x^{2}");
  });
});


test("ASCII comparisons inside a restriction preserve explicit curve bounds", () => {
  const row = expression("(t,t{t<=0.5})", "ink", { domain: { min: "0.1", max: "0.3" } });
  expect(buildDocument([row]).expressions[0].source).toContain("0.1\\le t\\le 0.3");
  const call = expression("max(1,2)", "ink");
  expect(buildDocument([call]).expressions[0].source).toBe("max(1,2)");
});
