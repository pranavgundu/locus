import { expect, test } from "bun:test";
import { call } from "./engine";

test("histogram density survives large widths", () => {
  const [bin] = call({ operation: "statistics", request: { operation: "histogram", values: [0, 1e308], bins: 1 } });
  expect(bin.density * (bin.upper - bin.lower)).toBeCloseTo(1, 12);
});
