import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { holdRows } from "../../src/io/current";
import { restore, retry, startAutosave } from "../../src/io/autosave";
import { useGraph } from "../../src/state/store";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, DEFAULT_VIEW, expression, newImage, type Row } from "../../src/state/model";

const key = "locus:autosave:v1";
const original = useGraph.getState();
const descriptors = new Map(["sessionStorage", "localStorage", "window"].map(k => [k, Object.getOwnPropertyDescriptor(globalThis, k)]));
let storage: Map<string, string>, legacy: Map<string, string>, timers: Map<number, () => void>, windowEvents: EventTarget;
let nextTimer: number;
const doc = () => ({ title: "Saved", rows: [expression("a=1", "ink", { id: "a", playing: true })], settings: { ...DEFAULT_SETTINGS }, view: { ...DEFAULT_VIEW }, camera: { ...DEFAULT_CAMERA, zoom: 2 }, mode: "3d" });
const write = (value: unknown) => storage.set(key, JSON.stringify(value));
beforeEach(() => {
  useGraph.setState({ ...original, title: "Fresh", rows: [expression("", "ink", { id: "fresh" })], past: [], future: [], lastEdit: null });
  storage = new Map(); timers = new Map(); nextTimer = 0; windowEvents = new EventTarget();
  legacy = new Map();
  Object.defineProperty(globalThis, "sessionStorage", { configurable: true, value: { getItem: (k: string) => storage.get(k) ?? null, setItem: (k: string, v: string) => storage.set(k, v) } });
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: { getItem: (k: string) => legacy.get(k) ?? null, removeItem: (k: string) => legacy.delete(k) } });
  Object.defineProperty(globalThis, "window", { configurable: true, value: {
    setTimeout: (fn: () => void) => { timers.set(++nextTimer, fn); return nextTimer; },
    clearTimeout: (id: number) => timers.delete(id),
    addEventListener: windowEvents.addEventListener.bind(windowEvents),
    removeEventListener: windowEvents.removeEventListener.bind(windowEvents),
  } });
});
afterEach(() => {
  useGraph.setState(original);
  for (const [k, descriptor] of descriptors) {
    if (descriptor) Object.defineProperty(globalThis, k, descriptor);
    else Reflect.deleteProperty(globalThis, k);
  }
});

test("restores the actual current session schema and pauses playback", () => {
  write(doc()); restore();
  expect(useGraph.getState()).toMatchObject({ title: "Saved", mode: "3d", camera: { zoom: 2 } });
  expect(useGraph.getState().rows[0]).toMatchObject({ latex: "a=1", playing: false });
  expect(useGraph.getState().past).toHaveLength(0);
});
test("older sessions receive new setting defaults", () => {
  write({ ...doc(), settings: { grid: false }, camera: undefined }); restore();
  expect(useGraph.getState().settings).toEqual({ ...DEFAULT_SETTINGS, grid: false });
});
test.each([null, [], 42, "x", {}, { rows: [] }].map(value => [value]))("ignores corrupt root data: %j", value => {
  write(value); restore(); expect(useGraph.getState().title).toBe("Fresh");
});
test("ignores invalid JSON and unavailable storage", () => {
  storage.set(key, "{broken"); restore(); expect(useGraph.getState().title).toBe("Fresh");
  Object.defineProperty(globalThis, "sessionStorage", { configurable: true, get: () => { throw new Error("Unavailable"); } });
  Object.defineProperty(globalThis, "localStorage", { configurable: true, get: () => { throw new Error("Unavailable"); } });
  expect(restore).not.toThrow();
});

const corruptRows: unknown[] = [
  null, {}, { id: "a", kind: "expression" }, { ...doc().rows[0], latex: 3 },
  { ...doc().rows[0], opacity: -1 }, { ...doc().rows[0], color: "invalid" },
  { ...doc().rows[0], slider: { min: 10, max: 0, step: 1 } },
  { ...doc().rows[0], slider: { min: -10, max: 10, step: -1 } },
  { ...doc().rows[0], matrix: { rows: 2, cols: 2, cells: [["1"]] } },
  { id: "a", kind: "note", text: null },
  { id: "a", kind: "folder", title: "F", collapsed: "yes", hidden: false },
  { id: "a", kind: "table", columns: null },
  { id: "a", kind: "table", columns: [{ id: "c", latex: "x_1", values: [null], hidden: false, color: "ink" }] },
];
test.each(corruptRows)("malformed nested row is rejected before render: %j", row => {
  write({ ...doc(), rows: [row] }); restore(); expect(useGraph.getState().title).toBe("Fresh");
});
test("one bad row does not take the rest of the graph with it", () => {
  const d = doc(); write({ ...d, rows: [...d.rows, { id: "b", kind: "note", text: 3 }] }); restore();
  expect(useGraph.getState()).toMatchObject({ title: "Saved", rows: [{ id: "a", latex: "a=1" }] });
});
test("duplicate row ids are told apart, and rows leave folders that are missing or in a loop", () => {
  const folder = (id: string, inside: string) => ({ id, kind: "folder", title: id, collapsed: false, hidden: false, folder: inside });
  const [a] = doc().rows;
  write({ ...doc(), rows: [a, a, { ...a, id: "lost", folder: "missing" }, { ...a, id: "in", folder: "f" }, folder("f", "g"), folder("g", "f"), folder("self", "self")] });
  restore();
  const { rows } = useGraph.getState();
  expect(rows).toHaveLength(7);
  expect(new Set(rows.map(r => r.id)).size).toBe(7);
  // One cut opens the loop; the row in it stays where it was.
  expect(rows.slice(2).map(r => r.folder)).toEqual([undefined, "f", undefined, "f", undefined]);
});
test.each([
  { decimals: -1 }, { decimals: 99 }, { decimals: 1.5 }, { fractions: "yes" },
  { angleMode: "gradians" }, { xLabel: null }, { sciAbove: null }, { sciAbove: 2.5 }, { grid: [] },
])("recovers the document and defaults the malformed setting: %j", patch => {
  write({ ...doc(), settings: { ...DEFAULT_SETTINGS, minorGrid: false, ...patch } }); restore();
  expect(useGraph.getState()).toMatchObject({ title: "Saved", settings: { ...DEFAULT_SETTINGS, minorGrid: false } });
  expect(useGraph.getState().rows[0]).toMatchObject({ latex: "a=1" });
});
test("recovers the document when finite endpoints produce an infinite span", () => {
  write({ ...doc(), view: { ...DEFAULT_VIEW, xMin: -1e308, xMax: 1e308 } }); restore();
  expect(useGraph.getState()).toMatchObject({ title: "Saved", view: DEFAULT_VIEW });
  expect(useGraph.getState().rows[0]).toMatchObject({ latex: "a=1" });
});
test("failed autosave preserves the prior snapshot and clears its error after retry", () => {
  write(doc());
  const stop = startAutosave();
  const setItem = globalThis.sessionStorage.setItem;
  try {
    globalThis.sessionStorage.setItem = () => { throw new Error("Storage full"); };
    useGraph.getState().setTitle("Pending");
    windowEvents.dispatchEvent(new Event("pagehide"));
    expect(JSON.parse(storage.get(key)!).title).toBe("Saved");
    expect(useGraph.getState().saveState).toMatchObject({ status: "error", message: expect.stringContaining("Save the graph as a file") });
    globalThis.sessionStorage.setItem = setItem;
    retry();
    expect(JSON.parse(storage.get(key)!).title).toBe("Pending");
    expect(useGraph.getState().saveState.status).toBe("idle");
  } finally { stop(); }
});
test("all supported row kinds survive a save/restore round trip", () => {
  const rows: Row[] = [
    { id: "f", kind: "folder", title: "F", collapsed: true, hidden: true },
    expression("a=1", "#abcdef", { id: "a", folder: "f", slider: { min: -2, max: 2, step: 0.1 } }),
    { id: "n", kind: "note", text: "Notes" },
    { id: "t", kind: "table", columns: [{ id: "c", latex: "x_1", values: ["1", ""], color: "ink", hidden: true }] },
  ];
  write({ ...doc(), rows }); restore();
  expect(useGraph.getState().rows).toEqual(rows.map(r => r.kind === "expression" ? { ...r, playing: false } : r));
});
test("autosave coalesces changes and includes the latest 3D camera", () => {
  const stop = startAutosave();
  try {
    useGraph.getState().setTitle("First"); useGraph.getState().setTitle("Last");
    useGraph.getState().setCamera({ ...DEFAULT_CAMERA, zoom: 3 });
    expect(timers.size).toBe(1);
    for (const fn of timers.values()) fn(); timers.clear();
    expect(JSON.parse(storage.get(key)!)).toMatchObject({ title: "Last", camera: { zoom: 3 } });
  } finally { stop(); }
});
test("a stream of changes cannot put a save off for longer than the maximum wait", () => {
  let now = 1_000_000, due = Infinity;
  const clock = spyOn(Date, "now").mockImplementation(() => now);
  const plain = window.setTimeout;
  window.setTimeout = ((fn: () => void, ms: number) => { due = now + ms; return plain(fn); }) as typeof window.setTimeout;
  const stop = startAutosave();
  try {
    // A spinning cube: the camera changes every frame.
    for (; now < due && now < 1_010_000; now += 16) useGraph.getState().setCamera({ ...DEFAULT_CAMERA, azimuth: now });
    expect(now - 1_000_000).toBeGreaterThan(1900);
    expect(now - 1_000_000).toBeLessThan(2100);
  } finally { stop(); clock.mockRestore(); }
});
test("a change that leaves the page unsaved asks before leaving, and a saved one does not", () => {
  const stop = startAutosave();
  const leave = () => { const e = new Event("beforeunload", { cancelable: true }); windowEvents.dispatchEvent(e); return e.defaultPrevented; };
  try {
    useGraph.getState().setTitle("Fits");
    expect(leave()).toBe(false);
    expect(JSON.parse(storage.get(key)!).title).toBe("Fits");
    globalThis.sessionStorage.setItem = () => { throw new DOMException("too big", "QuotaExceededError"); };
    useGraph.getState().setTitle("Does not fit");
    expect(leave()).toBe(true);
    expect(useGraph.getState().saveState.message).toContain("too big to autosave");
  } finally { stop(); }
});
test("rows held for an animation export are what is saved", () => {
  const stop = startAutosave();
  try {
    holdRows(doc().rows as Row[]);
    useGraph.setState({ rows: [expression("a=2.6", "ink", { id: "a" })] });
    windowEvents.dispatchEvent(new Event("pagehide"));
    expect(JSON.parse(storage.get(key)!).rows[0].latex).toBe("a=1");
  } finally { holdRows(null); stop(); }
});
test("selection changes do not save and disposal cancels pending work", () => {
  const stop = startAutosave();
  useGraph.getState().select("fresh", "replace"); expect(timers.size).toBe(0);
  useGraph.getState().setTitle("Pending"); stop();
  expect(timers.size).toBe(0);
});
test("the first tab after the update adopts the old shared graph, and only once", () => {
  legacy.set(key, JSON.stringify(doc())); restore();
  expect(useGraph.getState().title).toBe("Saved");
  expect(legacy.has(key)).toBe(false);
});
test("a tab's own graph wins over the old shared graph", () => {
  write({ ...doc(), title: "This tab" }); legacy.set(key, JSON.stringify(doc())); restore();
  expect(useGraph.getState().title).toBe("This tab");
});
test("AVIF data URLs remain valid saved image rows", () => {
  const image = { ...newImage("data:image/avif;base64,AAAA", "photo", 1), id: "avif" };
  write({ ...doc(), rows: [image] }); restore();
  expect(useGraph.getState().title).toBe("Saved");
  expect(useGraph.getState().rows).toEqual([image]);
});
test("leaving the page flushes the last edit before debounce expires", () => {
  const stop = startAutosave();
  try {
    useGraph.getState().setTitle("Last keystroke");
    windowEvents.dispatchEvent(new Event("pagehide"));
    expect(JSON.parse(storage.get(key)!)).toMatchObject({ title: "Last keystroke" });
  } finally { stop(); }
});

test("migration survives an untouched reload and preserves the source on quota failure", () => {
  legacy.set(key, JSON.stringify(doc()));
  const write = sessionStorage.setItem;
  sessionStorage.setItem = () => { throw new Error("quota"); };
  restore();
  expect(legacy.has(key)).toBe(true);
  sessionStorage.setItem = write;
  restore();
  expect(legacy.has(key)).toBe(false);
  useGraph.setState({ title: "Fresh" });
  restore();
  expect(useGraph.getState().title).toBe("Saved");
});
