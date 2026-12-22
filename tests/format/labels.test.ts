import { expect, test } from "bun:test";
import { formatPointLabel } from "../../src/lib/format";

test("point labels interpolate numbered points and independent coordinate precision", () => {
  expect(formatPointLabel("P{n}: ({x:.2f}, {y:.0f})", { x: -1.234, y: 4.7 }, 2)).toBe("P3: (−1.23, 5)");
  expect(formatPointLabel("{x} + {x}", { x: 1.23456, y: 0 }, 0, 3)).toBe("1.23 + 1.23");
  expect(formatPointLabel("{x:.99f} {custom}", { x: 1, y: 0 }, 0)).toBe("{x:.99f} {custom}");
});

test("{z} is the height of a point in 3D and stays as typed in 2D", () => {
  expect(formatPointLabel("({x}, {y}, {z:.1f})", { x: 1, y: 2, z: -3 }, 0)).toBe("(1, 2, −3.0)");
  expect(formatPointLabel("{z}", { x: 1, y: 2 }, 0)).toBe("{z}");
});
