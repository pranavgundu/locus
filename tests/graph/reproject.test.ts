import { expect, test } from "bun:test";
import { covers, reprojection, type ViewFrame } from "../../src/graph/reproject";

const v = (over: Partial<ViewFrame> = {}): ViewFrame => ({ cx: 0, cy: 0, sx: 100, sy: 100, width: 800, height: 600, dpr: 2, ...over });
// Sampled window: x in [-6,6], y in [-4.5,4.5] around the view [-4,4]x[-3,3].
const bounds = { x_min: -6, x_max: 6, y_min: -4.5, y_max: 4.5 };

test("no gap, not pending, or no bounds means not needed", () => {
  expect(reprojection(v(), v({ cx: 1 }), bounds, true).needed).toBe(false);
  expect(reprojection(v(), v({ cx: 5 }), bounds, false).needed).toBe(false);
  expect(reprojection(v(), v({ cx: 5 }), null, true).needed).toBe(false);
  expect(reprojection(null, v({ cx: 5 }), bounds, true).needed).toBe(false);
  expect(covers(v({ cx: 1 }), bounds)).toBe(true);
  expect(covers(v({ cx: 5 }), bounds)).toBe(false);
});

// The stored frame shows [-4,4]x[-3,3]; the uploaded window is smaller than that.
const small = { x_min: -2, x_max: 2, y_min: -1.5, y_max: 1.5 };

test("pan: translation only, gaps around the uploaded window", () => {
  const r = reprojection(v(), v({ cx: 3 }), small, true);
  expect(r.needed).toBe(true);
  if (!r.needed) return;
  expect(r.scale).toEqual({ x: 1, y: 1 });
  expect(r.offset.x).toBeCloseTo(300);
  expect(r.offset.y).toBeCloseTo(0);
  // Window spans x 0..300 px (left part off screen) and y 150..450 px.
  expect(r.gaps).toEqual([
    { x0: 0, y0: 0, x1: 800, y1: 150 },
    { x0: 0, y0: 450, x1: 800, y1: 600 },
    { x0: 300, y0: 150, x1: 800, y1: 450 },
  ]);
});

test("a window that already holds the stored frame is not reprojected", () => {
  expect(reprojection(v(), v({ cx: 3 }), bounds, true).needed).toBe(false);
});

test("pan up: y flips", () => {
  const r = reprojection(v(), v({ cy: 2 }), small, true);
  expect(r.needed).toBe(true);
  if (!r.needed) return;
  expect(r.offset.y).toBeCloseTo(-200);
});

test("zoom out: scale below one, gaps on all sides", () => {
  const r = reprojection(v(), v({ sx: 50, sy: 50 }), { x_min: -3, x_max: 3, y_min: -2, y_max: 2 }, true);
  expect(r.needed).toBe(true);
  if (!r.needed) return;
  expect(r.scale.x).toBeCloseTo(2);
  expect(r.gaps.length).toBe(4);
  // A new pixel at the centre maps to the old centre.
  expect(400 * r.scale.x + r.offset.x).toBeCloseTo(400);
});

test("zoom in and pan combine", () => {
  const r = reprojection(v(), v({ sx: 200, sy: 200, cx: 1 }), { x_min: -0.5, x_max: 0.5, y_min: -1, y_max: 1 }, true);
  expect(r.needed).toBe(true);
  if (!r.needed) return;
  expect(r.scale.x).toBeCloseTo(0.5);
  // The new view centre (world x=1) sits at old screen x = 400 + 100.
  expect(400 * r.scale.x + r.offset.x).toBeCloseTo(500);
});

test("ratio beyond the cap is skipped", () => {
  const small = { x_min: -1, x_max: 1, y_min: -1, y_max: 1 };
  expect(reprojection(v(), v({ sx: 49, sy: 49 }), small, true).needed).toBe(false);
  expect(reprojection(v(), v({ sx: 201, sy: 201 }), small, true).needed).toBe(false);
  expect(reprojection(v(), v({ sx: 50, sy: 50 }), small, true).needed).toBe(true);
});

test("resize or density change invalidates the stored frame", () => {
  expect(reprojection(v(), v({ cx: 3, width: 801 }), bounds, true).needed).toBe(false);
  expect(reprojection(v(), v({ cx: 3, height: 500 }), bounds, true).needed).toBe(false);
  expect(reprojection(v(), v({ cx: 3, dpr: 1 }), bounds, true).needed).toBe(false);
});

test("stale pixels that all lie inside the uploaded window are not blitted", () => {
  // Zooming out within a window that already holds the whole old view: nothing to add.
  expect(reprojection(v(), v({ sx: 50, sy: 50 }), bounds, true).needed).toBe(false);
});

test("a jump with no overlap with the stored frame is skipped", () => {
  expect(reprojection(v(), v({ cx: 50 }), { x_min: 40, x_max: 41, y_min: -1, y_max: 1 }, true).needed).toBe(false);
});
