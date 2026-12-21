import { describe, expect, test } from "bun:test";
import { tileScissors } from "../../src/graph/culling";
import type { ImplicitLayer } from "../../src/graph/types";

const layer = (extra: Partial<ImplicitLayer>): ImplicitLayer => ({
  kind: "implicit", shader: {} as never, color: [0, 0, 0], alpha: 1, width: 2, ...extra,
});
const view = { cx: 0, cy: 0, sx: 10, sy: 10 };
const known = { x_min: -100, x_max: 100, y_min: -100, y_max: 100 };

describe("tileScissors", () => {
  test("draws everything when the layer has no tiles", () => {
    expect(tileScissors(layer({}), view, 1, 200, 100)).toBeNull();
  });
  test("maps world rectangles to padded framebuffer pixels", () => {
    const rects = tileScissors(layer({ tiles: [[0, 2, -1, 1]], tilesBounds: known }), view, 1, 200, 100)!;
    expect(rects).toEqual([[100, 40, 20, 20]]);
  });
  test("rectangles that share a world edge never overlap in pixels", () => {
    const rects = tileScissors(layer({ tiles: [[0, 0.33, 0, 1], [0.33, 0.7, 0, 1], [0.7, 1.1, 0, 1]], tilesBounds: known }), { ...view, cx: 0.013 }, 1, 203, 101)!;
    for (let i = 0; i < rects.length; i++) for (let j = i + 1; j < rects.length; j++) {
      const [a, b] = [rects[i], rects[j]];
      expect(a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]).toBe(false);
    }
  });
  test("an empty rectangle list draws nothing", () => {
    expect(tileScissors(layer({ tiles: [[1, 1, 1, 1]], tilesBounds: known }), view, 1, 200, 100)).toEqual([]);
  });
  test("falls back to a full draw when the view leaves the computed bounds", () => {
    const small = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
    expect(tileScissors(layer({ tiles: [[0, 1, 0, 1]], tilesBounds: small }), view, 1, 200, 100)).toBeNull();
  });
  test("clips to the band being drawn", () => {
    const rects = tileScissors(layer({ tiles: [[-10, 10, -5, 5]], tilesBounds: known }), view, 1, 200, 100, [0, 0, 200, 50])!;
    expect(rects).toEqual([[0, 0, 200, 50]]);
  });
  test("a lower resolution scales the rectangles", () => {
    const rects = tileScissors(layer({ tiles: [[0, 2, 0, 2]], tilesBounds: known }), view, 0.5, 100, 50)!;
    expect(rects[0]).toEqual([50, 25, 10, 10]);
  });
});
