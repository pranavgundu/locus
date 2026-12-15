import { afterEach, beforeAll, expect, test } from "bun:test";
import { fromDesmos } from "../src/io/desmos";
import { saveGraphFile } from "../src/io/graph-file";
import { validSavedGraph } from "../src/io/saved-graph";
import { shareFragment } from "../src/io/share";
import { subscribeNotice } from "../src/lib/notice";
import { DEFAULT_VIEW, validView } from "../src/state/model";
import { useGraph } from "../src/state/store";
import init, { engine } from "../src/wasm/locus_wasm.js";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});
const initial = useGraph.getState();
afterEach(() => { useGraph.setState(initial); });
const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));

test("solve respects the original domain, both cube-root branches and the angle mode", () => {
  const solve = (source: string, interval = [-10, 10]) =>
    (call({ operation: "symbolic", action: "solve", source, interval, context: { angle_mode: "degrees" } }).roots ?? [])
      .map((r: { value: number }) => r.value);
  expect(solve("sqrt(x)^2=-1")).toEqual([]);
  expect(solve("cbrt(x)^2=4")).toEqual([-8, 8]);
  expect(solve("sin(x)=0.5", [25, 35])).toEqual([30]);
});

test("comparison groups, chains and large consecutive integers retain their meaning", () => {
  const evaluate = (source: string) => call({ operation: "evaluate", source }).value;
  expect(evaluate("(3 < 2) == (4 < 3)")).toBe(true);
  expect(evaluate("1 < 2 < 3")).toBe(true);
  expect(evaluate("[1000000000000...1000000000002]").map((n: { value: number }) => n.value))
    .toEqual([1000000000000, 1000000000001, 1000000000002]);
  expect(evaluate("[100000000000000000...100000000000000000]")).toHaveLength(1);
});

test("quoted separators are ignored and histogram density survives large widths", () => {
  const [table] = call({ operation: "table_import", source: '"x;x",y\n1,2', options: { header: true, decimal_comma: false } });
  expect(table.columns.map((c: { name: string }) => c.name)).toEqual(["x;x", "y"]);
  const [bin] = call({ operation: "statistics", request: { operation: "histogram", values: [0, 1e308], bins: 1 } });
  expect(bin.density * (bin.upper - bin.lower)).toBeCloseTo(1, 12);
});

test("large imported styles can still be saved and reopened", () => {
  const graph = fromDesmos({ expressions: { list: [
    { type: "expression", latex: "y=x", lineWidth: "101", pointSize: "240", labelSize: "111", showLabel: true },
    { type: "expression", latex: "y=2x" },
  ] } });
  expect(validSavedGraph({ ...graph, view: graph.view ?? DEFAULT_VIEW })).toBe(true);
  expect(graph.rows[0]).toMatchObject({ lineWidth: 100, pointSize: 100 });
});

test("oversized documents warn before issuing an unreadable link or file", async () => {
  const note = (size: number) => useGraph.setState({ rows: [{ id: "n", kind: "note", text: "a".repeat(size * 1024 * 1024) }] });
  note(9);
  expect(await shareFragment()).toHaveProperty("error");
  note(33);
  let message = "";
  const off = subscribeNotice(text => { message = text; });
  try { saveGraphFile(); } finally { off(); }
  expect(message).toContain("32 MiB");
});

test("finite endpoints must allow a finite padded sampling window", () => {
  expect(validView({ ...DEFAULT_VIEW, xMax: 1.6e308 })).toBe(false);
  expect(validView({ ...DEFAULT_VIEW, xMax: 1e100 })).toBe(true);
});
