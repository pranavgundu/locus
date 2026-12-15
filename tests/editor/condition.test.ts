import { expect, test } from "bun:test";
import { buildDocument, conditionHolds, conditionId, withConditions } from "../../src/engine/document";
import { imagePlacements } from "../../src/graph/images";
import { expression, newImage, type Row } from "../../src/state/model";
import type { SceneRow } from "../../src/lib/types";

const folder = (id: string, extra: Partial<Row> = {}): Row => ({ id, kind: "folder", title: id, collapsed: false, hidden: false, ...extra } as Row);
const value = (id: string, v: SceneRow["value"]): [string, SceneRow] => [id, { id, value: v, error: null } as SceneRow];

test("conditions are evaluated as hidden rows and reach everything inside a folder", () => {
  const rows: Row[] = [
    folder("f", { showWhen: "a>2" }),
    expression("y=x", "ink", { id: "line", folder: "f", showWhen: "b<1" }),
    expression("y=2x", "ink", { id: "free" }),
  ];
  const doc = buildDocument(rows);
  expect(doc.expressions.find((e) => e.id === conditionId("f"))?.source).toBe("\\left(a>2\\right)");
  expect(doc.styles.get(conditionId("f"))?.hidden).toBe(true);
  expect(doc.styles.get("line")?.when).toEqual([conditionId("line"), conditionId("f")]);
  expect(doc.styles.get("free")?.when).toBeUndefined();
  // Both hold: drawn. The folder's is false: hidden, and the free row is untouched.
  const scene = (f: SceneRow["value"], line: SceneRow["value"]) =>
    withConditions({ doc, rows: new Map([value(conditionId("f"), f), value(conditionId("line"), line)]) });
  expect(scene({ type: "bool", value: true }, { type: "number", value: 1 }).doc.styles.get("line")?.hidden).toBe(false);
  const off = scene({ type: "bool", value: false }, { type: "bool", value: true });
  expect(off.doc.styles.get("line")?.hidden).toBe(true);
  expect(off.doc.styles.get("free")?.hidden).toBe(false);
  // The document it came from is left alone.
  expect(doc.styles.get("line")?.hidden).toBe(false);
});

test("true or a nonzero number shows; false, 0 and undefined hide; an error or no answer yet hides nothing", () => {
  const row = (v: SceneRow["value"], error: string | null = null) => ({ id: "c", value: v, error } as SceneRow);
  expect(conditionHolds(row({ type: "bool", value: true }))).toBe(true);
  expect(conditionHolds(row({ type: "number", value: 3 }))).toBe(true);
  expect(conditionHolds(row({ type: "bool", value: false }))).toBe(false);
  expect(conditionHolds(row({ type: "number", value: 0 }))).toBe(false);
  expect(conditionHolds(row({ type: "undefined", value: null }))).toBe(false);
  expect(conditionHolds(row(null, "unknown variable 'b'"))).toBe(true);
  expect(conditionHolds(undefined)).toBe(true);
});

test("an image in a folder whose condition is false is not placed", () => {
  const image = { ...newImage("data:image/png;base64,AAAA", "pic", 1), id: "img", folder: "f", center: "", width: "", height: "", angle: "", opacity: "" } as Row;
  const rows: Row[] = [folder("f", { showWhen: "a>2" }), image];
  const scene = (holds: boolean) => new Map([value(conditionId("f"), { type: "bool", value: holds })]);
  expect(imagePlacements(rows, scene(true), false).length).toBe(1);
  expect(imagePlacements(rows, scene(false), false).length).toBe(0);
});
