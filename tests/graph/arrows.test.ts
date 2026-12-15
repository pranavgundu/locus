import { expect, test } from "bun:test";
import { MIN_ARROW_SHARE, withMinimumReach } from "../../src/graph/layers";

const seg = (x: number, y: number, dx: number, dy: number) => ({ start: { x, y }, end: { x: x + dx, y: y + dy }, magnitude: Math.hypot(dx, dy) });
const length = (s: ReturnType<typeof seg>) => Math.hypot(s.end.x - s.start.x, s.end.y - s.start.y);

test("weak vectors are stretched to a visible length along their own direction", () => {
  const [long, weak] = withMinimumReach([seg(0, 0, 0.8, 0), seg(1, 1, 0.0006, 0.0008)]);
  expect(length(long)).toBeCloseTo(0.8);
  expect(length(weak)).toBeCloseTo(0.8 * MIN_ARROW_SHARE);
  expect((weak.end.y - weak.start.y) / (weak.end.x - weak.start.x)).toBeCloseTo(0.8 / 0.6);
});

test("long arrows and equal-length slope marks are untouched, and a zero vector stays a point", () => {
  const marks = [seg(0, 0, 0.4, 0.1), seg(1, 0, 0.1, 0.4)];
  expect(withMinimumReach(marks)).toEqual(marks);
  const [zero] = withMinimumReach([seg(2, 2, 0, 0), seg(0, 0, 1, 0)]);
  expect(length(zero)).toBe(0);
  expect(withMinimumReach([])).toEqual([]);
});
