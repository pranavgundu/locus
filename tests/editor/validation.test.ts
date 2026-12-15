import { expect, test } from "bun:test";
import { buildDocument } from "../../src/engine/document";
import { evaluateExpression } from "../../src/lib/expr";
import { pasteTargetIsLive } from "../../src/components/paste";
import { expression, type ImageRow, type TableRow } from "../../src/state/model";

test("numeric-bound expressions accept tabs as ordinary whitespace", () => {
  expect(evaluateExpression("2\t+3")).toBe(5);
  expect(evaluateExpression("2 \t +\n 3")).toBe(5);
});

test("table cells and image placement cannot introduce notebook assignments", () => {
  const table: TableRow = { id: "table", kind: "table", columns: [
    { id: "x", latex: "x_1", values: ["(a=7)", "max(1,2)"], color: "ink", hidden: false },
    { id: "y", latex: "y_1", values: ["1", "2"], color: "ink", hidden: false },
  ] };
  const image: ImageRow = {
    id: "image", kind: "image", src: "data:image/png;base64,AA==", name: "image",
    center: "(a=7,0)", width: "a=7", height: "1", angle: "0", opacity: "1", hidden: false,
  };
  const doc = buildDocument([table, image, expression("a=2", "ink")]);
  expect(doc.expressions.find(row => row.id === "table#c0")?.source).toContain("\\frac{0}{0}");
  expect(doc.expressions.find(row => row.id === "table#c0")?.source).toContain("\\left(max(1,2)\\right)");
  expect(doc.expressions.find(row => row.id === "image#width")?.source).toBe("\\frac{0}{0}");
  expect(doc.expressions.find(row => row.id === "image#center")?.source).toBe("\\frac{0}{0}");
  expect(doc.expressions.some(row => row.source === "a=7")).toBe(false);
});

test("asynchronous keypad paste retains its original live editor and ignores removed ones", () => {
  const original = {}, newlyActive = {};
  // Changing active editor must not redirect the pending paste.
  expect(pasteTargetIsLive(original, [original, newlyActive], null)).toBe(true);
  expect(pasteTargetIsLive(original, [], null)).toBe(false);
  expect(pasteTargetIsLive(original, [], original)).toBe(true);
});
