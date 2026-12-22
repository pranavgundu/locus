import { beforeAll, expect, test } from "bun:test";
import { buildDocument } from "../../src/engine/document";
import { tableToCsv } from "../../src/io/csv";
import { MAX_IMPORT_ROWS, detectDelimiter, importDelimited, numberCell, parseDelimited } from "../../src/lib/csv";
import { newTable, tableFromImport } from "../../src/lib/table";
import init, { engine } from "../../src/wasm/locus_wasm.js";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});

test("quoted multiline headers and decimal-comma exponents survive CSV export and re-import", () => {
  const data = importDelimited('"time\n(seconds)";value\n1,25e3;2\n2,5e3;4\n');
  expect(data.delimiter).toBe(";");
  expect(data.names).toEqual(["time\n(seconds)", "value"]);
  expect(data.decimalComma).toBe(true);
  expect(data.columns[0]).toEqual([String.raw`1.25\cdot 10^{3}`, String.raw`2.5\cdot 10^{3}`]);
  const { table } = tableFromImport(data, [], "times.csv");
  expect(importDelimited(tableToCsv(table)).columns).toEqual(data.columns);
});

test("a large file below the size cap keeps the first 10,000 rows", () => {
  const imported = importDelimited("x,y\n" + "1,2\n".repeat(150_000));
  expect(imported.columns.map(c => c.length)).toEqual([MAX_IMPORT_ROWS, MAX_IMPORT_ROWS]);
  expect(imported.messages[0]).toContain("150,000");
});

test("quoted fields keep delimiters, quotes and line breaks", () => {
  expect(parseDelimited('a,"b,c","d ""q"" e"\n1,"two\nlines",3\n', ",")).toEqual([["a", "b,c", 'd "q" e'], ["1", "two\nlines", "3"]]);
  expect(parseDelimited("1,2\r\n\r\n3,4\r\n", ",")).toEqual([["1", "2"], ["3", "4"]]);
  expect(parseDelimited("1,,3\n,,\n4,5,", ",")).toEqual([["1", "", "3"], ["4", "5", ""]]);
});

test("the delimiter is found from the first lines, ignoring quoted commas", () => {
  expect(detectDelimiter("a\tb\n1\t2")).toBe("\t");
  expect(detectDelimiter("a;b\n1,5;2,5")).toBe(";");
  expect(detectDelimiter('"a,b";c\n1;2')).toBe(";");
  expect(detectDelimiter("x,y\n1,2\n3,4")).toBe(",");
});

test("a header row is detected, and numbers-only files have none", () => {
  const withHeader = importDelimited("x,y\n1,2\n3,4");
  expect(withHeader.names).toEqual(["x", "y"]);
  expect(withHeader.columns).toEqual([["1", "3"], ["2", "4"]]);
  const bare = importDelimited("1,2\n3,4");
  expect(bare.names).toBeNull();
  expect(bare.columns).toEqual([["1", "3"], ["2", "4"]]);
});

test("decimal commas are read in semicolon files and quoted comma files", () => {
  const semi = importDelimited("x;y\n1,5;2,25\n3;4,125");
  expect(semi.decimalComma).toBe(true);
  expect(semi.columns).toEqual([["1.5", "3"], ["2.25", "4.125"]]);
  const quoted = importDelimited('x,y\n"1,5","2,25"\n"3,5","4,5"');
  expect(quoted.columns).toEqual([["1.5", "3.5"], ["2.25", "4.5"]]);
  expect(importDelimited("x\ty\n1,5\t2,5\n3,5\t4").columns[0]).toEqual(["1.5", "3.5"]);
});

test("thousands separators are not mistaken for decimals", () => {
  expect(importDelimited('v,w\n"1,234","5,678"\n"9,001",2').columns).toEqual([["1234", "9001"], ["5678", "2"]]);
  expect(importDelimited("v;w\n1.234,5;1\n2.000,25;2").columns[0]).toEqual(["1234.5", "2000.25"]);
  expect(importDelimited('v,w\n"1,234.5",1\n"2,000.25",2').columns[0]).toEqual(["1234.5", "2000.25"]);
  // A dot decimal anywhere rules a decimal comma out.
  expect(importDelimited("v;w\n1.5;1\n2.5;2").decimalComma).toBe(false);
});

test("missing markers become empty cells and text columns are skipped with a message", () => {
  const out = importDelimited("name,height,weight\nAnn,1.6,NA\nBob,1.8,75\nCy,,80\n");
  expect(out.columns).toEqual([["1.6", "1.8", ""], ["", "75", "80"]]);
  expect(out.names).toEqual(["height", "weight"]);
  expect(out.messages.join(" ")).toContain("Skipped text column: name");
});

test("signs, unicode minus, spaces and scientific notation", () => {
  expect(numberCell("−3.5", false)).toBe("-3.5");
  expect(numberCell("+2", false)).toBe("2");
  expect(numberCell(".5", false)).toBe("0.5");
  expect(numberCell("-.5", false)).toBe("-0.5");
  expect(numberCell("7.", false)).toBe("7");
  expect(numberCell(" 1 234,5 ", true)).toBe("1234.5");
  expect(numberCell("1.5e-3", false)).toBe("1.5\\cdot 10^{-3}");
  expect(numberCell("abc", false)).toBeNull();
  expect(numberCell("1,2,3", false)).toBeNull();
  expect(numberCell("", false)).toBe("");
});

test("a BOM, ragged rows and a missing trailing newline are tolerated", () => {
  const out = importDelimited("﻿x,y\n1,2\n3\n4,5");
  expect(out.names).toEqual(["x", "y"]);
  expect(out.columns).toEqual([["1", "3", "4"], ["2", "", "5"]]);
});

test("rows beyond the cap are cut with a message, and nothing numeric is an error", () => {
  const text = "x,y\n" + Array.from({ length: MAX_IMPORT_ROWS + 5 }, (_, i) => `${i},${i * 2}`).join("\n");
  const out = importDelimited(text);
  expect(out.columns[0].length).toBe(MAX_IMPORT_ROWS);
  expect(out.messages.join(" ")).toContain("first 10,000 of 10,005 rows");
  expect(() => importDelimited("a,b\nc,d")).toThrow("No numeric columns");
  expect(() => importDelimited("")).toThrow("empty");
});

test("an imported table takes free names and notes the headers it could not keep", () => {
  const out = tableFromImport(importDelimited("Height (cm),Weight\n150,50\n160,60"), [], "people.csv");
  expect(out.table.columns.map((c) => c.latex)).toEqual(["x_1", "y_1"]);
  expect(out.table.columns[0].hidden).toBe(true);
  expect(out.table.columns.map((c) => c.values)).toEqual([["150", "160"], ["50", "60"]]);
  expect(out.note?.text).toBe("people.csv: x_1 = Height (cm); y_1 = Weight");
  // Headers that are already valid names are kept as they are.
  const named = tableFromImport(importDelimited("t_1,v_{2}\n1,2\n2,3"), [], "a.csv");
  expect(named.table.columns.map((c) => c.latex)).toEqual(["t_1", "v_{2}"]);
  expect(named.note).toBeUndefined();
  // A second import does not reuse the first one's names.
  const second = tableFromImport(importDelimited("1,2\n3,4"), [out.table], "b.csv");
  expect(second.table.columns.map((c) => c.latex)).toEqual(["x_2", "y_2"]);
  // Three columns and a single column.
  expect(tableFromImport(importDelimited("1,2,3\n4,5,6"), [], "c.csv").table.columns.map((c) => c.latex)).toEqual(["x_1", "y_1", "z_1"]);
  const single = tableFromImport(importDelimited("5\n6\n7"), [], "d.csv").table;
  expect(single.columns[0].values).toEqual(["1", "2", "3"]);
  expect(single.columns[1].values).toEqual(["5", "6", "7"]);
  void newTable;
});

test("imported cells evaluate in the engine, scientific notation included", () => {
  const { table } = tableFromImport(importDelimited("x_1;y_1\n1,5;2e-3\n2;4"), [], "e.csv");
  const result = JSON.parse(engine(JSON.stringify({
    operation: "scene", latex: true, document: { expressions: buildDocument([table]).expressions },
    viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 10 },
  })));
  const values = result.rows.map((r: { value?: { value?: unknown[] } }) => r.value?.value);
  expect(JSON.stringify(values)).toContain("0.002");
  expect(JSON.stringify(values)).toContain("1.5");
});

test("one column of decimal commas stays one column", () => {
  const one = importDelimited("3,14\n2,05\n1,41\n");
  expect([one.columns, one.decimalComma, one.messages]).toEqual([[["3.14", "2.05", "1.41"]], true, []]);
  // Without a leading zero these could be two integer columns: read so, and said.
  const either = importDelimited("3,14\n2,71\n");
  expect(either.columns).toEqual([["3", "2"], ["14", "71"]]);
  expect(either.messages.join()).toContain("column break");
  expect(importDelimited("1,2\n2,4\n").messages).toEqual([]);
});

test("math in a cell is exported as its value", () => {
  const table = newTable([]);
  table.columns[0].values = ["1", "2", "3"];
  table.columns[1].values = ["\\frac{1}{2}", "2\\pi", "\\frac{1}{0}"];
  expect(tableToCsv(table, [undefined, [0.5, 2 * Math.PI, NaN]])).toBe("x_1,y_1\r\n1,0.5\r\n2,6.283185307179586\r\n3,\r\n");
});
