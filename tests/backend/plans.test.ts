import { expect, test } from "bun:test";
import { cachedPlanText, setPlanText, stringifyRequest, textKey } from "../../src/engine/backend/plans";

test("a request splices a cached plan text into the same JSON value", () => {
  const plan = { rows: [1], graphs: [] };
  const request = { operation: "sample_scene", ids: ["a"], prepared: plan };
  const text = stringifyRequest(request);
  expect(JSON.parse(text)).toEqual(request);
  expect(cachedPlanText(plan)).toBe(JSON.stringify(plan));
  setPlanText(plan, '{"rows":[1],"graphs":[]}');
  expect(stringifyRequest({ prepared: plan })).toBe('{"prepared":{"rows":[1],"graphs":[]}}');
  expect(stringifyRequest({ operation: "x" })).toBe('{"operation":"x"}');
  expect(textKey("abc")).toBe(textKey("abc"));
  expect(textKey("abc")).not.toBe(textKey("abd"));
  expect(textKey("x".repeat(100000)).length).toBeLessThan(24);
});
