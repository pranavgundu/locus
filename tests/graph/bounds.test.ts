import { expect, test } from "bun:test";
import { DEFAULT_VIEW, validView } from "../../src/state/model";

test("finite endpoints must allow a finite padded sampling window", () => {
  expect(validView({ ...DEFAULT_VIEW, xMax: 1.6e308 })).toBe(false);
  expect(validView({ ...DEFAULT_VIEW, xMax: 1e100 })).toBe(true);
});
