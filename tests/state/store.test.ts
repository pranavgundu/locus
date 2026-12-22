import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { DEFAULT_TITLE, useGraph, visibleRows } from "../../src/state/store";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, DEFAULT_VIEW, blockEnd, expression, hiddenFolderIds, type Row } from "../../src/state/model";

const original = useGraph.getState();
const row = (id: string, folder?: string) => expression(`${id}=1`, "ink", { id, folder });
const folder = (id = "f", collapsed = false): Row => ({ id, kind: "folder", title: id, collapsed, hidden: false });
const ids = () => useGraph.getState().rows.map(r => r.id);
beforeEach(() => useGraph.setState({ ...original, rows: [row("a"), row("b"), row("c")], selection: [], focus: null, active: null, past: [], future: [], lastEdit: null }));
afterEach(() => useGraph.setState(original));

describe("document history", () => {
  test("editing, undo, redo and branching preserve immutable snapshots", () => {
    const before = useGraph.getState().rows;
    useGraph.getState().updateRow("a", { latex: "a=2" });
    expect((before[0] as ReturnType<typeof row>).latex).toBe("a=1");
    useGraph.getState().undo(); expect(useGraph.getState().rows).toBe(before);
    useGraph.getState().redo(); expect((useGraph.getState().rows[0] as ReturnType<typeof row>).latex).toBe("a=2");
    useGraph.getState().undo(); useGraph.getState().setTitle("Branch");
    expect(useGraph.getState().future).toHaveLength(0);
    useGraph.getState().redo(); expect(useGraph.getState().title).toBe("Branch");
  });
  test("typing coalesces per row and undo starts a fresh edit group", () => {
    useGraph.getState().updateRow("a", { latex: "a=2" }, "type:a");
    useGraph.getState().updateRow("a", { latex: "a=3" }, "type:a");
    expect(useGraph.getState().past).toHaveLength(1);
    useGraph.getState().updateRow("b", { latex: "b=4" }, "type:b");
    expect(useGraph.getState().past).toHaveLength(2);
    useGraph.getState().undo(); useGraph.getState().undo();
    expect((useGraph.getState().rows[0] as ReturnType<typeof row>).latex).toBe("a=1");
    useGraph.getState().updateRow("a", { latex: "a=5" }, "type:a");
    expect(useGraph.getState().past).toHaveLength(1);
  });
  test("one drag is one step however long it rests, and the next drag is another", () => {
    // The store numbers presses from the page's pointer events; without a page the mark is set by hand.
    const edit = (v: number) => useGraph.getState().updateRow("a", { latex: `a=${v}` }, "slide:a");
    edit(2);
    useGraph.setState({ lastEdit: { key: "slide:a", at: performance.now() - 5000 } });
    edit(3);
    expect(useGraph.getState().past).toHaveLength(2);
    useGraph.setState({ lastEdit: { key: "slide:a", at: performance.now(), drag: 1 } });
    edit(4);
    expect(useGraph.getState().past).toHaveLength(3);
  });
  test("unchanged edits and missing rows preserve redo and history", () => {
    useGraph.getState().setTitle("Edited"); useGraph.getState().undo();
    const before = useGraph.getState();
    useGraph.getState().updateRow("missing", { latex: "x" });
    useGraph.getState().updateRow("a", { latex: "a=1" });
    useGraph.getState().setSettings({ grid: before.settings.grid });
    useGraph.getState().removeRows(["missing"]);
    expect(useGraph.getState().past).toBe(before.past);
    expect(useGraph.getState().future).toBe(before.future);
    expect(useGraph.getState().rows).toBe(before.rows);
  });
  test("history is bounded and view gestures do not create document edits", () => {
    for (let i = 0; i < 250; i++) useGraph.getState().setSettings({ decimals: i % 13 });
    expect(useGraph.getState().past).toHaveLength(200);
    const past = useGraph.getState().past;
    useGraph.getState().setView({ xMin: -1, xMax: 1, yMin: -1, yMax: 1 });
    expect(useGraph.getState().past).toBe(past);
  });
  test("clearing resets the whole graph in one undoable step", () => {
    const camera = { azimuth: 0.75, elevation: 0.2, zoom: 2.5 }, view = { xMin: -2, xMax: 2, yMin: -1, yMax: 1 };
    useGraph.setState({ title: "Saved", mode: "3d", camera, view, settings: { ...DEFAULT_SETTINGS, grid: false, ticker: "a\\to a+1" }, tickerRunning: true });
    useGraph.getState().clearAll();
    expect(useGraph.getState()).toMatchObject({ title: DEFAULT_TITLE, mode: "2d", camera: DEFAULT_CAMERA, view: DEFAULT_VIEW, settings: DEFAULT_SETTINGS, tickerRunning: false });
    expect(useGraph.getState().rows).toHaveLength(1);
    expect(useGraph.getState().rows[0]).toMatchObject({ kind: "expression", latex: "" });
    expect(useGraph.getState().past).toHaveLength(1);
    useGraph.getState().undo();
    expect(ids()).toEqual(["a", "b", "c"]);
    expect(useGraph.getState()).toMatchObject({ title: "Saved", mode: "3d", camera, view, settings: { grid: false, ticker: "a\\to a+1" } });
  });
  test("import undo restores the replaced document, viewport, and camera", () => {
    const camera = { azimuth: 0.75, elevation: 0.2, zoom: 2.5 };
    useGraph.setState({ view: DEFAULT_VIEW, mode: "3d", camera });
    const imported = { title: "Import", rows: [row("z")], settings: { ...DEFAULT_SETTINGS, grid: false }, view: { xMin: 0, xMax: 1, yMin: 0, yMax: 1 } };
    useGraph.getState().load(imported);
    expect(useGraph.getState()).toMatchObject({ view: imported.view, mode: "2d", camera: DEFAULT_CAMERA });
    useGraph.getState().undo(); expect(ids()).toEqual(["a", "b", "c"]);
    expect(useGraph.getState()).toMatchObject({ view: DEFAULT_VIEW, mode: "3d", camera });
    useGraph.getState().redo(); expect(ids()).toEqual(["z"]);
    expect(useGraph.getState()).toMatchObject({ view: imported.view, mode: "2d", camera: DEFAULT_CAMERA });
  });
});

test("undo and redo never set a paused slider going", () => {
  const { setState, getState } = useGraph;
  const playing = (on: boolean) => ({ rows: getState().rows.map(r => r.id === "a" ? { ...r, playing: on } as Row : r) });
  setState({ rows: [row("a"), row("b")], past: [], future: [] });
  getState().commit(() => playing(true));
  getState().updateRow("b", { latex: "b=2" });
  setState(playing(false));
  getState().undo();
  expect(getState().rows[0]).toMatchObject({ playing: false });
  getState().undo(); getState().redo(); getState().redo();
  expect(getState().rows[0]).toMatchObject({ playing: false });
});

describe("folders, selection and focus", () => {
  test("insertion inherits a folder, and a folder added inside a folder nests", () => {
    useGraph.setState({ rows: [folder(), row("a", "f"), row("b")] });
    useGraph.getState().insertRow(row("c"), "a", false);
    expect(useGraph.getState().rows[2].folder).toBe("f");
    useGraph.getState().insertRow(folder("g"), "f", false);
    expect(useGraph.getState().rows[1].folder).toBe("f");
  });
  test("an expired insertion anchor appends instead of jumping to the top", () => {
    useGraph.getState().insertRow(row("d"), "deleted", false);
    expect(ids()).toEqual(["a", "b", "c", "d"]);
  });
  test("moving before itself or its selected neighbor is a no-op", () => {
    useGraph.getState().moveRows(["b", "c"], "c");
    expect(ids()).toEqual(["a", "b", "c"]);
    expect(useGraph.getState().past).toHaveLength(0);
  });
  test("moving a folder plus a selected member keeps membership intact", () => {
    useGraph.setState({ rows: [folder(), row("a", "f"), row("b", "f"), row("c")] });
    useGraph.getState().moveRows(["f", "a"], null);
    expect(ids()).toEqual(["c", "f", "a", "b"]);
    expect(useGraph.getState().rows.slice(2).map(r => r.folder)).toEqual(["f", "f"]);
  });
  test("moving a member out of a folder detaches only that member", () => {
    useGraph.setState({ rows: [folder(), row("a", "f"), row("b", "f"), row("c")] });
    useGraph.getState().moveRows(["a"], null);
    expect(ids()).toEqual(["f", "b", "c", "a"]);
    expect(useGraph.getState().rows.at(-1)?.folder).toBeUndefined();
    expect(useGraph.getState().rows[1].folder).toBe("f");
  });
  test("nested folders: collapse, hide, delete and move act on everything inside", () => {
    // f ⊃ { a, g ⊃ { b, h ⊃ { c } } }, then d outside.
    const nested = (): Row[] => [folder("f"), row("a", "f"), { ...folder("g"), folder: "f" }, row("b", "g"), { ...folder("h"), folder: "g" }, row("c", "h"), row("d")];
    useGraph.setState({ rows: nested() });
    useGraph.getState().updateRow("g", { collapsed: true });
    expect(visibleRows(useGraph.getState().rows).map(r => r.id)).toEqual(["f", "a", "g", "d"]);
    expect([...hiddenFolderIds([...nested().slice(0, 2), { ...folder("g"), folder: "f", hidden: true }, ...nested().slice(3)])].sort()).toEqual(["g", "h"]);
    // Moving the middle folder to the end carries both levels and leaves it nested where it was asked.
    useGraph.setState({ rows: nested() });
    useGraph.getState().moveRows(["g"], null);
    expect(ids()).toEqual(["f", "a", "d", "g", "b", "h", "c"]);
    expect(useGraph.getState().rows.find(r => r.id === "g")?.folder).toBeUndefined();
    expect(useGraph.getState().rows.find(r => r.id === "h")?.folder).toBe("g");
    // A folder cannot move into itself or anything inside it.
    useGraph.setState({ rows: nested(), past: [] });
    useGraph.getState().moveRows(["f"], "c", "h");
    expect(ids()).toEqual(nested().map(r => r.id));
    expect(useGraph.getState().past).toHaveLength(0);
    // Into another folder: g and all it holds join d's new folder.
    useGraph.setState({ rows: [...nested(), folder("k")] });
    useGraph.getState().moveRows(["g"], null, "k");
    expect(ids()).toEqual(["f", "a", "d", "k", "g", "b", "h", "c"]);
    expect(useGraph.getState().rows.find(r => r.id === "g")?.folder).toBe("k");
    expect(blockEnd(useGraph.getState().rows, "k")).toBe("c");
    // Deleting the outer folder deletes every level.
    useGraph.setState({ rows: nested() });
    useGraph.getState().removeRows(["f"]);
    expect(ids()).toEqual(["d"]);
  });
  test("deleting a folder clears member selection, active editor and focus", () => {
    useGraph.setState({ rows: [folder(), row("a", "f"), row("b")], selection: ["f", "a"], active: "a", focus: { id: "a", atEnd: true, seq: 1 } });
    useGraph.getState().removeRows(["f"]);
    expect(ids()).toEqual(["b"]);
    expect(useGraph.getState().selection).toEqual([]);
    expect(useGraph.getState().active).toBeNull();
    expect(useGraph.getState().focus).toBeNull();
  });
  test("undoing insertion and importing clear stale UI references", () => {
    useGraph.getState().insertRow(row("d")); useGraph.getState().select("d", "replace"); useGraph.getState().setActive("d");
    useGraph.getState().undo();
    expect(useGraph.getState().selection).toEqual([]);
    expect(useGraph.getState().active).toBeNull();
    expect(useGraph.getState().focus).toBeNull();
  });
  test("deleting all rows leaves one editable blank and undo recovers them", () => {
    useGraph.getState().removeRows(ids());
    expect(useGraph.getState().rows).toHaveLength(1);
    expect(useGraph.getState().rows[0]).toMatchObject({ kind: "expression", latex: "" });
    useGraph.getState().undo(); expect(ids()).toEqual(["a", "b", "c"]);
  });
  test("range selection includes intervening rows in both directions", () => {
    useGraph.getState().select("c", "replace"); useGraph.getState().select("a", "range");
    expect(new Set(useGraph.getState().selection)).toEqual(new Set(["a", "b", "c"]));
    useGraph.getState().select("b", "toggle");
    expect(new Set(useGraph.getState().selection)).toEqual(new Set(["a", "c"]));
  });
  test("unknown selection targets cannot poison the next range selection", () => {
    useGraph.getState().select("deleted", "replace"); useGraph.getState().select("b", "range");
    expect(useGraph.getState().selection).toEqual(["b"]);
  });
  test("collapsed folders hide their members without dropping definitions", () => {
    const rows = [folder("f", true), row("a", "f"), row("b")];
    expect(visibleRows(rows).map(r => r.id)).toEqual(["f", "b"]);
    expect(rows).toHaveLength(3);
  });
});

// Repeatable state-machine exploration. Each seed exercises a different sequence
// of edits, deletion, reordering and history traversal; failures report the seed.
for (let seed = 1; seed <= 64; seed++) test(`document operation invariants, seed ${seed}`, () => {
  let random = seed;
  const pick = (n: number) => { random = (Math.imul(random, 1664525) + 1013904223) >>> 0; return random % n; };
  for (let step = 0; step < 100; step++) {
    const state = useGraph.getState(), id = state.rows[pick(state.rows.length)].id;
    switch (pick(7)) {
      case 0: state.insertRow(row(`s${seed}r${step}`), id); break;
      case 1: state.select(id, "toggle"); state.removeRows([id]); break;
      case 2: state.updateRow(id, { hidden: Boolean(pick(2)) }); break;
      case 3: state.moveRows([id], pick(2) ? null : id); break;
      case 4: state.undo(); break;
      case 5: state.redo(); break;
      case 6: state.focusRow(id); state.setActive(id); break;
    }
    const now = useGraph.getState(), live = new Set(now.rows.map(r => r.id));
    expect(live.size).toBe(now.rows.length);
    expect(now.rows.length).toBeGreaterThan(0);
    expect(now.selection.every(id => live.has(id))).toBe(true);
    expect(now.active === null || live.has(now.active)).toBe(true);
    expect(now.focus === null || live.has(now.focus.id)).toBe(true);
    expect(now.past.length).toBeLessThanOrEqual(200);
  }
});


test("selection excludes collapsed members and cannot duplicate a replacement ID", () => {
  useGraph.setState({ rows: [row("a"), folder(), row("b", "f"), row("c")] });
  useGraph.getState().select("b", "replace");
  useGraph.getState().setActive("b");
  useGraph.getState().updateRow("f", { collapsed: true });
  expect(useGraph.getState()).toMatchObject({ selection: [], active: null });
  useGraph.getState().select("a", "replace");
  useGraph.getState().select("c", "range");
  expect(useGraph.getState().selection).toEqual(["a", "f", "c"]);
  useGraph.getState().replaceRow("c", expression("c=2", "ink", { id: "c" }));
  expect(useGraph.getState().selection).toEqual(["a", "f", "c"]);
});

test("a row deep inside a hidden folder is not drawn, but its definition still counts", async () => {
  const { buildDocument } = await import("../../src/engine/document");
  const rows: Row[] = [{ ...folder("f"), hidden: true }, { ...folder("g"), folder: "f" }, expression("y=x", "ink", { id: "deep", folder: "g" }), expression("y=2x", "ink", { id: "out" })];
  const doc = buildDocument(rows);
  expect(doc.styles.get("deep")?.hidden).toBe(true);
  expect(doc.styles.get("out")?.hidden).toBe(false);
  expect(doc.expressions.some(e => e.id === "deep")).toBe(true);
});

test("a row picked on the graph opens the folders around it without an undo step", () => {
  useGraph.setState({ rows: [folder("f", true), { ...folder("g", true), folder: "f" }, row("a", "g"), folder("h", true), row("b", "h")] });
  useGraph.getState().showRow("a");
  expect(useGraph.getState()).toMatchObject({ selection: ["a"], chosen: false, shown: { id: "a" }, past: [] });
  expect(visibleRows(useGraph.getState().rows).map(r => r.id)).toEqual(["f", "g", "a", "h"]);
  useGraph.getState().showRow("gone");
  expect(useGraph.getState().selection).toEqual(["a"]);
});

test("only a selection made from the list counts as chosen, until a row is typed in", () => {
  useGraph.getState().select("a", "replace");
  expect(useGraph.getState().chosen).toBe(false);
  useGraph.getState().select("a", "replace", true);
  expect(useGraph.getState().chosen).toBe(true);
  useGraph.getState().setActive("a");
  expect(useGraph.getState().chosen).toBe(false);
  useGraph.getState().selectAll();
  expect(useGraph.getState()).toMatchObject({ selection: ["a", "b", "c"], chosen: true });
});

test("a row added to a collapsed folder, or moved in with the keyboard, opens it", () => {
  useGraph.setState({ rows: [folder("f", true), row("a", "f"), row("b")] });
  useGraph.getState().moveRows(["b"], null, "f");
  expect(visibleRows(useGraph.getState().rows).map(r => r.id)).toEqual(["f"]);
  useGraph.getState().insertRow(row("c"), "f");
  expect(visibleRows(useGraph.getState().rows).map(r => r.id)).toEqual(["f", "c", "a", "b"]);
  useGraph.setState({ rows: [folder("f", true), row("a", "f"), row("b")] });
  useGraph.getState().moveRows(["b"], null, "f", true);
  expect(visibleRows(useGraph.getState().rows).map(r => r.id)).toEqual(["f", "a", "b"]);
});

test("a new graph has square units on the graph paper there is", () => {
  useGraph.setState({ graphSize: { width: 1000, height: 500 } });
  useGraph.getState().clearAll();
  expect(useGraph.getState().view).toEqual({ xMin: -10, xMax: 10, yMin: -5, yMax: 5 });
  useGraph.getState().load({ title: "", rows: [], settings: DEFAULT_SETTINGS });
  expect(useGraph.getState().view).toEqual({ xMin: -10, xMax: 10, yMin: -5, yMax: 5 });
});
