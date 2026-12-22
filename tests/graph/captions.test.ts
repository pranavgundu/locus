import { expect, test } from "bun:test";
import { axisCaptions, labelStride, type Rect } from "../../src/graph/captions";
import { axisTicks } from "../../src/graph/axes";
import { DEFAULT_SETTINGS, type GraphSettings } from "../../src/state/model";

const width = 800, height = 600;
const layout = (view: [number, number, number, number], patch: Partial<GraphSettings> = {}, avoid: Rect | null = null) => {
  const s = { ...DEFAULT_SETTINGS, ...patch }, [x0, x1, y0, y1] = view, sx = width / (x1 - x0), sy = height / (y1 - y0);
  const log = { x: !!s.xLog, y: !!s.yLog }, measure = (text: string, name: boolean) => text.length * (name ? 8 : 6);
  const toX = (v: number) => (v - x0) * sx, toY = (v: number) => (y1 - v) * sy;
  const out = axisCaptions({ settings: s, width, height, scale: 1, log, measure, avoid, toX, toY,
    x: axisTicks(log.x, x0, x1, sx, s.gridSpacing, s.xTickStep), y: axisTicks(log.y, y0, y1, sy, s.gridSpacing, s.yTickStep),
    origin: { x: log.x ? -1 : toX(0), y: log.y ? height + 1 : toY(0) } });
  const box = (c: (typeof out.numbers)[number], name = false): Rect => {
    const w = measure(c.text, name), h = name ? 19.2 : 13;
    return { w, h, x: c.align === "left" ? c.x : c.align === "right" ? c.x - w : c.x - w / 2, y: c.baseline === "top" ? c.y : c.baseline === "bottom" ? c.y - h : c.y - h / 2 };
  };
  return { ...out, boxes: [...out.numbers.map((c) => box(c)), ...out.names.map((c) => box(c, true))] };
};
const hit = (a: Rect, b: Rect) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

const crowded: [string, [number, number, number, number], Partial<GraphSettings>][] = [
  ["a typed step of pi/2 far out", [-60, 60, -45, 45], { xTickStep: "pi/2" }],
  ["a typed step of 1 on a wide view", [-50, 50, -37, 37], { xTickStep: "1", yTickStep: "1" }],
  ["the closest spacing far from zero", [990, 1010, -7, 7], { gridSpacing: 30 }],
  ["a view near the zoom limit", [1 - 3e-8, 1 + 3e-8, 1 - 2e-8, 1 + 2e-8], {}],
  ["log axes close together", [-3, 6, -2, 4], { xLog: true, yLog: true, gridSpacing: 30 }],
  ["names in the corners", [-20, -1, -13, -1], { xLabel: "time", yLabel: "height" }],
  ["both axes off to the lower left", [1, 20, 1, 13], { xLabel: "time", yLabel: "height" }],
];
for (const [name, view, patch] of crowded) test(`axis text stays whole and apart: ${name}`, () => {
  const { boxes, numbers } = layout(view, patch);
  expect(numbers.length).toBeGreaterThan(3);
  boxes.forEach((a, i) => {
    expect(a.x).toBeGreaterThanOrEqual(0); expect(a.x + a.w).toBeLessThanOrEqual(width);
    expect(a.y).toBeGreaterThanOrEqual(0); expect(a.y + a.h).toBeLessThanOrEqual(height);
    for (const b of boxes.slice(i + 1)) expect(hit(a, b)).toBe(false);
  });
});
test("skipped ticks keep round values, whichever part of the axis is in view", () => {
  expect([labelStride(9, 40), labelStride(50, 40), labelStride(12, 40, true)]).toEqual([5, 1, 4]);
  for (const from of [0, 3, 7]) {
    const labels = layout([from - 50, from + 50, -100, -30], { xTickStep: "1" }).numbers.filter((c) => c.align === "center").map((c) => Number(c.text.replace("−", "-")));
    expect(labels.every((v) => v % 5 === 0)).toBe(true);
  }
});
test("wide numbers move to the right of an axis that has no room on its left", () => {
  const y = layout([-1e-6, 4e-5, -1.2e-5, 1.2e-5]).numbers.filter((c) => c.baseline === "middle");
  expect(y.length).toBeGreaterThan(2);
  expect(y.every((c) => c.align === "left")).toBe(true);
});
test("the zoom buttons hide no number and no name", () => {
  const avoid = { x: 750, y: 14, w: 36, h: 140 };
  const { boxes, names } = layout([-3, 17, -13, 1], { xLabel: "time", yLabel: "height" }, avoid);
  expect(names).toHaveLength(2);
  for (const b of boxes) expect(hit(b, avoid)).toBe(false);
});
