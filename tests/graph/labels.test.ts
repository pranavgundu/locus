import { expect, test } from "bun:test";
import { pointLabelLayout, traceLabelPlace } from "../../src/graph/guides";
import { traceNumber } from "../../src/graph/ticks";
import { canZoom } from "../../src/graph/aspect";

test("coordinate labels stay inside the graph and flip only when they must", () => {
  expect(traceLabelPlace({ x: 100, y: 100 }, 60, 390, 600)).toEqual({ left: 110, top: 74 });
  // Close to the edge of a phone, but with room: still to the right.
  expect(traceLabelPlace({ x: 260, y: 100 }, 110, 390, 600).left).toBe(270);
  expect(traceLabelPlace({ x: 380, y: 100 }, 110, 390, 600).left).toBe(260);
  expect(traceLabelPlace({ x: 100, y: 5 }, 60, 390, 600).top).toBe(13);
  expect(traceLabelPlace({ x: 300, y: 60 }, 60, 390, 600, { avoid: { x: 340, y: 14, w: 36, h: 140 } }).left).toBe(230);
});
test("an automatic point label turns inward at the edges; a chosen side is kept", () => {
  const at = (x: number, y: number) => ({ x, y, width: 800, height: 600, text: 50 });
  const side = (row: Parameters<typeof pointLabelLayout>[0], x: number, y: number) => { const l = pointLabelLayout(row, at(x, y)); return [l.x, l.y]; };
  expect(side({}, 400, 300)).toEqual([0, -1]);
  expect(side({}, 790, 300)).toEqual([-1, -1]);
  expect(side({}, 400, 4)).toEqual([0, 0]);
  expect(side({ labelAnchor: "above-right" }, 790, 4)).toEqual([0, -1]);
});
test("traced coordinates tell neighbouring pixels apart at any zoom", () => {
  expect(traceNumber(0.123456, 0.02, 4)).toBe("0.1235");
  expect(traceNumber(1.0000001003, 1e-10, 4)).toBe("1.0000001003");
  expect(traceNumber(-6.31e-8, 1e-9, 4)).toBe("−6.3×10⁻⁸");
  expect(traceNumber(1e-14, 1e-16, 4)).toBe("1×10⁻¹⁴");
  expect(traceNumber(1e-14, 0.02, 4)).toBe("0");
  expect(traceNumber(2.5e31, 1e29, 4)).toBe("2.5×10³¹");
});
test("zoom buttons stop at the limits", () => {
  const view = (w: number) => ({ xMin: 0, xMax: w, yMin: 0, yMax: w });
  expect([canZoom(view(20), true), canZoom(view(20), false), canZoom(view(1.1e9), false), canZoom(view(1.1e9), true), canZoom(view(1.1e-9), true)]).toEqual([true, true, false, true, false]);
});
