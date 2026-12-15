import { expect, test } from "bun:test";
import { call } from "./engine";

test("quoted separators are ignored in CSV headers", () => {
  const [table] = call({ operation: "table_import", source: '"x;x",y\n1,2', options: { header: true, decimal_comma: false } });
  expect(table.columns.map((c: { name: string }) => c.name)).toEqual(["x;x", "y"]);
});
