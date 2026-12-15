import { expect, test } from "bun:test";
import { call } from "./engine";

test("solve respects the original domain, both cube-root branches and the angle mode", () => {
  const solve = (source: string, interval = [-10, 10]) =>
    (call({ operation: "symbolic", action: "solve", source, interval, context: { angle_mode: "degrees" } }).roots ?? [])
      .map((r: { value: number }) => r.value);
  expect(solve("sqrt(x)^2=-1")).toEqual([]);
  expect(solve("cbrt(x)^2=4")).toEqual([-8, 8]);
  expect(solve("sin(x)=0.5", [25, 35])).toEqual([30]);
});
