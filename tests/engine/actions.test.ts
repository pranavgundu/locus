import { expect, test } from "bun:test";
import { actionParts, isAction } from "../../src/engine/actions";

test("a named action row splits into its name and body", () => {
  expect(actionParts("I=a\\to a+2")).toEqual({ name: "I", body: "a\\to a+2" });
  expect(actionParts("I_{1}=a\\to a+2,b\\to 0")).toEqual({ name: "I_{1}", body: "a\\to a+2,b\\to 0" });
});

test("an unnamed action keeps its whole text as the body", () => {
  expect(actionParts("a\\to a+2")).toEqual({ name: null, body: "a\\to a+2" });
  expect(isAction("I=a\\to a+2")).toBe(true);
});

test("a plain definition is not an action", () => {
  expect(actionParts("a=2")).toEqual({ name: null, body: "a=2" });
  expect(isAction("a=2")).toBe(false);
});
