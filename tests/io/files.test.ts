import { claimedDoc } from "../../src/io/versions";
import { expect, test } from "bun:test";
import { useGraph } from "../../src/state/store";
import { expression } from "../../src/state/model";
import { subscribeNotice } from "../../src/lib/notice";
import { openGraphFile, serializeGraph } from "../../src/io/files";

test("a graph file restores rows, title and view, and starts a fresh history", async () => {
  useGraph.setState({ title: "Parabola", rows: [expression("y=x^2", "ink", { id: "a" })] });
  const text = serializeGraph();
  useGraph.setState({ title: "Other", rows: [], past: [{} as never], future: [] });
  expect(await openGraphFile(new File([text], "parabola.locus.json"))).toBeNull();
  const s = useGraph.getState();
  expect(s.title).toBe("Parabola");
  expect(s.rows.map((r) => r.id)).toEqual(["a"]);
  expect(s.past).toEqual([]);
});

test("files that are not graphs are refused and leave the document alone", async () => {
  useGraph.setState({ title: "Keep", rows: [] });
  expect(await openGraphFile(new File(["not json"], "x.json"))).toMatch(/not a Locus graph/);
  expect(await openGraphFile(new File(['{"title":"Cut sh'], "x.locus"))).toMatch(/damaged/);
  expect(await openGraphFile(new File(['{"title":"T","rows":[{"kind":"note"}]}'], "x.locus"))).toMatch(/damaged/);
  expect(await openGraphFile(new File(['{"graph":{},"expressions":{"list":[]}}'], "x.json"))).toMatch(/Desmos/);
  expect(await openGraphFile(new File(['{"hello":1}'], "x.locus.json"))).toMatch(/not a Locus graph/);
  expect(useGraph.getState().title).toBe("Keep");
});

test("a file with a bad row opens without it, and says so", async () => {
  useGraph.setState({ title: "Old", rows: [expression("y=1", "ink")], past: [] });
  const graph = { title: "Mostly fine", rows: [expression("y=x", "ink", { id: "a" }), { id: "b", kind: "expression" }], view: { xMin: -1, xMax: 1, yMin: -1, yMax: 1 } };
  let message = "";
  const off = subscribeNotice(text => { message = text; });
  try { expect(await openGraphFile(new File([JSON.stringify(graph)], "x.locus"))).toBeNull(); } finally { off(); }
  expect(useGraph.getState().rows.map(r => r.id)).toEqual(["a"]);
  // Version history is not running here, so Undo keeps the old graph instead.
  expect(message).toBe("1 damaged row was left out. Undo brings back the graph you had.");
  useGraph.getState().undo();
  expect(useGraph.getState().title).toBe("Old");
});

test("an id is handed on to a reload and not to a duplicated tab", () => {
  const items = new Map([["locus:doc:v1", "first"]]);
  const storage = { getItem: (k: string) => items.get(k) ?? null, setItem: (k: string, v: string) => void items.set(k, v) };
  expect(claimedDoc(storage)).toBe("first");
  // A duplicate copies the storage while the first page is open.
  expect(claimedDoc(storage)).toBeNull();
  // The page cleared the mark on its way out: a reload.
  items.delete("locus:doc:live");
  expect(claimedDoc(storage)).toBe("first");
});
