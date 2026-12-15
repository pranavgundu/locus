import { expect, test } from "bun:test";
import { ExpressionShaderCache, PhaseAnchors, type ShaderProgram } from "../../src/graph/shaders";
const program = (tape: number[][]): ShaderProgram => ({ version: 1, inputs: 2, nodes: tape.length, prelude: "", function: "", phases: [{ tape }] });

test("camera-relative phases preserve cancellation before float32 conversion", () => {
  // (x - 1e12)^2 + x*y. Coefficients are propagated in the source order.
  const p = program([[1,0,0,0],[0,0,0,1e12],[4,0,1,0],[5,2,2,0],[1,1,0,0],[5,0,4,0],[3,3,5,0]]);
  const anchors = new PhaseAnchors(p);
  const c = anchors.update([1e12,0,0]);
  expect(c[0]).toBe(0); expect(c[1]).toBe(0); expect(c[2]).toBe(Math.fround(1e12));
  expect(c[4]).toBe(1); expect(c[7]).toBe(1);
  expect(anchors.update([1e12,0,0])).toBe(c);
});

test("phase coefficients reproduce quadratic values and gradients locally", () => {
  // 2*x*y + x*x
  const anchors=new PhaseAnchors(program([[1,0,0,0],[1,1,0,0],[0,0,0,2],[5,0,1,0],[5,3,2,0],[5,0,0,0],[3,4,5,0]]));
  const c=anchors.update([3,4,0]);
  const dx=.01,dy=-.02;
  const value=c[0]+c[1]*dx+c[2]*dy+c[4]*dx*dx+c[7]*dx*dy;
  const expected=2*(3+dx)*(4+dy)+(3+dx)**2;
  expect(Math.sin(value)).toBeCloseTo(Math.sin(expected),5);
  expect(c[1]+2*c[4]*dx+c[7]*dy).toBeCloseTo(2*(3+dx)+2*(4+dy),6);
});

test("one driver program serves changing values and independent phase instances", () => {
  let compilations = 0;
  const gl = {
    VERTEX_SHADER: 1, FRAGMENT_SHADER: 2, LINK_STATUS: 3, ACTIVE_UNIFORMS: 4,
    getExtension: () => null, createProgram: () => { compilations++; return {}; },
    createShader: () => ({}), shaderSource() {}, compileShader() {}, attachShader() {},
    linkProgram() {}, detachShader() {}, deleteShader() {}, deleteProgram() {},
    getProgramParameter: (_: unknown, key: number) => key === 3 ? true : 0,
  } as unknown as WebGL2RenderingContext;
  const cache = new ExpressionShaderCache(gl, error => { throw error; }, () => {});
  const make = (a: number) => ({ ...program([[1,0,0,0],[0,0,0,a],[5,0,1,0]]), constants: [a, 2] });
  const first = make(1), second = make(2);
  const one = cache.get(first)!;
  const handle = one.program, anchors = one.anchors;
  expect(Array.from(one.constants)).toEqual([1,2,0,0]);
  expect(one.anchors.update([3,0,0])[1]).toBe(1);
  const two = cache.get(second)!;
  expect(two.program).toBe(handle);
  // Layers fetched before drawing must keep their own values.
  expect(Array.from(one.constants)).toEqual([1,2,0,0]);
  expect(one.anchors).toBe(anchors);
  expect(two.anchors).not.toBe(one.anchors);
  expect(Array.from(two.constants)).toEqual([2,2,0,0]);
  expect(two.anchors.update([3,0,0])[1]).toBe(2);
  expect(cache.get(first)!.anchors).toBe(anchors);
  expect(cache.get(first)!.anchors.update([3,0,0])[1]).toBe(1);
  expect(compilations).toBe(1);
  cache.dispose();
});
