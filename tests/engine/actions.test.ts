import { expect, spyOn, test } from "bun:test";
import * as backend from "../../src/engine/backend";
import { actionParts, isAction, runSource } from "../../src/engine/actions";
import { useGraph } from "../../src/state/store";
import { expression } from "../../src/state/model";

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

test("an action reads definitions with the decimal comma, as the graph does", async () => {
  const original = useGraph.getState();
  let sources: string[] = [];
  const stub = spyOn(backend, "engine").mockImplementation(async (request: any) => {
    if (request.operation === "latex_source") return request.latex;
    sources = request.notebook.expressions.map((e: { source: string }) => e.source);
    return {};
  });
  try {
    useGraph.setState({ rows: [expression("a=0,5", "ink")], settings: { ...original.settings, decimalComma: true } });
    await runSource("a->a+1");
    expect(sources).toEqual(["a=0.5"]);
  } finally {
    stub.mockRestore(); useGraph.setState(original);
  }
});
