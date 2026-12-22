import { expect, test } from "bun:test";
import { fitName } from "../../src/graph/captions";

const measure = (text: string) => text.length * 10;

test("an axis name that fits is left alone, and a long one ends in an ellipsis inside its room", () => {
  expect(fitName("time (s)", 80, measure)).toBe("time (s)");
  const cut = fitName("the number of students enrolled", 125, measure);
  expect(cut).toBe("the number…");
  expect(measure(cut)).toBeLessThanOrEqual(125);
  expect(fitName("name", 5, measure)).toBe("");
  expect(fitName("", 0, measure)).toBe("");
});
