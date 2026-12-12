import { expect, test } from "bun:test";
import { MAX_VERSIONS, hashText, isStarter, previewOf, versionsToDrop, type VersionMeta } from "../src/io/version-policy";
import { expression } from "../src/state/model";

const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;
const now = Date.UTC(2026, 11, 12, 12);
let next = 1;
const v = (doc: string, ago: number, bytes = 1000): VersionMeta => ({ id: next++, doc, at: now - ago, title: doc, rows: 1, preview: [], bytes, hash: String(next) });
const kept = (metas: VersionMeta[]) => {
  const drop = versionsToDrop(metas, now);
  return metas.filter((m) => !drop.has(m.id));
};

test("the last hour is kept whole", () => {
  const metas = Array.from({ length: 30 }, (_, i) => v("a", i * 2 * MINUTE));
  expect(kept(metas).length).toBe(30);
});

test("older versions thin to one per ten minutes, then one a day, then one a week", () => {
  // Every two minutes from 2 to 4 hours ago: one per ten-minute slot is left.
  const day = Array.from({ length: 60 }, (_, i) => v("a", 2 * HOUR + i * 2 * MINUTE));
  expect(kept(day).length).toBeLessThanOrEqual(13);
  expect(kept(day).length).toBeGreaterThanOrEqual(12);
  // Hourly from 2 to 5 days ago: one per day.
  const days = Array.from({ length: 72 }, (_, i) => v("a", 2 * DAY + i * HOUR));
  expect(kept(days).length).toBeLessThanOrEqual(4);
  // Daily from 40 to 60 days ago: about one per week.
  const weeks = Array.from({ length: 21 }, (_, i) => v("a", 40 * DAY + i * DAY));
  expect(kept(weeks).length).toBeLessThanOrEqual(4);
  // What is kept in a slot is its newest version.
  const slot = [v("a", 3 * HOUR + 1 * MINUTE), v("a", 3 * HOUR + 3 * MINUTE)];
  const left = kept(slot.map((m) => ({ ...m, at: Math.floor((now - 3 * HOUR) / (10 * MINUTE)) * 10 * MINUTE + (m === slot[0] ? 5 : 1) * MINUTE })));
  expect(left.length).toBe(1);
  expect(left[0].id).toBe(slot[0].id);
});

test("each graph is thinned on its own", () => {
  // Two graphs edited in the same ten minutes a day ago both keep a version.
  const metas = [v("a", 5 * HOUR), v("b", 5 * HOUR + MINUTE)];
  expect(kept(metas).length).toBe(2);
});

test("past the limits, the oldest go first but every graph keeps its newest", () => {
  const metas = [...Array.from({ length: MAX_VERSIONS + 20 }, (_, i) => v("busy", i * 10_000)), v("old", 300 * DAY)];
  const left = kept(metas);
  expect(left.length).toBe(MAX_VERSIONS);
  expect(left.some((m) => m.doc === "old")).toBe(true);
  // Too many bytes: the big old versions go.
  const big = [v("a", 10 * MINUTE, 50 * 1024 * 1024), v("a", 20 * MINUTE, 50 * 1024 * 1024), v("a", MINUTE, 10)];
  expect(kept(big).map((m) => m.bytes)).toEqual([50 * 1024 * 1024, 10]);
});

test("untouched graphs are not saved, and previews show the first rows with something in them", () => {
  expect(isStarter({ title: "Untitled graph", rows: [expression("", "prussian")] }, "Untitled graph")).toBe(true);
  expect(isStarter({ title: "Untitled graph", rows: [expression("y=x", "prussian")] }, "Untitled graph")).toBe(false);
  expect(isStarter({ title: "Mine", rows: [expression("", "prussian")] }, "Untitled graph")).toBe(false);
  const rows = [expression("", "prussian"), expression("y=x^2", "prussian"), { id: "n", kind: "note" as const, text: "  hello " },
    expression("a=1", "prussian"), expression("b=2", "prussian")];
  expect(previewOf(rows)).toEqual([{ math: "y=x^2" }, { text: "hello" }, { math: "a=1" }]);
  expect(hashText("abc")).not.toBe(hashText("abd"));
  expect(hashText("abc")).toBe(hashText("abc"));
});
