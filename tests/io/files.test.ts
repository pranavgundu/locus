import { claimedDoc } from "../../src/io/versions";
import { expect, test } from "bun:test";
import { useGraph } from "../../src/state/store";
import { expression } from "../../src/state/model";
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
  expect(await openGraphFile(new File(["not json"], "x.locus.json"))).toMatch(/not a Locus graph/);
  expect(await openGraphFile(new File(['{"hello":1}'], "x.locus.json"))).toMatch(/not a Locus graph/);
  expect(useGraph.getState().title).toBe("Keep");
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
