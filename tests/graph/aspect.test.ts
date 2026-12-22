import { expect, test } from "bun:test";
import { zoomBlocked } from "../../src/graph/aspect";

test("a view past a zoom limit can be zoomed back toward it, but not further out", () => {
  expect(zoomBlocked(1e10, 0.5)).toBe(false);
  expect(zoomBlocked(4e10, 2)).toBe(true);
  expect(zoomBlocked(1e-11, 2)).toBe(false);
  expect(zoomBlocked(2.5e-12, 0.5)).toBe(true);
  expect(zoomBlocked(20, 2)).toBe(false);
  // Two fingers moving together only pan.
  expect(zoomBlocked(2e10, 1)).toBe(false);
});
