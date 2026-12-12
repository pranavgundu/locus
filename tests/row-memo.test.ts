import { expect, test } from "bun:test";
import { RowMemo } from "../src/graph/row-memo";

test("derived row data is reused until the style changes or the theme epoch moves", () => {
  const memo = new RowMemo<{ n: number }>(), g = {}, style = { color: "--ink" };
  let builds = 0;
  const get = (s: object) => memo.get(g, s, () => ({ n: ++builds }));
  const first = get(style);
  expect(get(style)).toBe(first);
  expect(get({ color: "--ink" })).toBe(first); // shallow-equal style
  expect(get({ color: "--red" })).not.toBe(first);
  const second = get({ color: "--red" });
  memo.invalidate(); // theme change: colours resolved from theme variables are stale
  const third = get({ color: "--red" });
  expect(third).not.toBe(second);
  expect(builds).toBe(3);
  expect(get({ color: "--red" })).toBe(third);
});
