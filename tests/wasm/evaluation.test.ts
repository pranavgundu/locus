import { expect, test } from "bun:test";
import { call } from "./engine";

test("comparison groups, chains and large consecutive integers retain their meaning", () => {
  const evaluate = (source: string) => call({ operation: "evaluate", source }).value;
  expect(evaluate("(3 < 2) == (4 < 3)")).toBe(true);
  expect(evaluate("1 < 2 < 3")).toBe(true);
  expect(evaluate("[1000000000000...1000000000002]").map((n: { value: number }) => n.value))
    .toEqual([1000000000000, 1000000000001, 1000000000002]);
  expect(evaluate("[100000000000000000...100000000000000000]")).toHaveLength(1);
});
