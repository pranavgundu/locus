import { expect, test } from "bun:test";
import { fromDesmos } from "../../src/io/desmos";
import { toDesmos } from "../../src/io/todesmos";
import { tableToCsv, tableToTsv } from "../../src/io/csv";
import { pasteTable } from "../../src/lib/table";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, expression, newImage, type ExpressionRow, type FolderRow, type NoteRow, type Row, type TableRow } from "../../src/state/model";

const folder: FolderRow = { id: "f", kind: "folder", title: "Pieces", collapsed: true, hidden: false };
const note: NoteRow = { id: "n", kind: "note", text: "Hello", folder: "f" };
const table: TableRow = { id: "t", kind: "table", hidden: false, columns: [
  { id: "c1", latex: "x_{1}", values: ["1", "2", "3"], color: "ink", hidden: true },
  { id: "c2", latex: "y_{1}", values: ["4", "5", "6"], color: "plum", hidden: false },
] };
const rows: Row[] = [
  expression("a=2", "prussian", { slider: { min: -3, max: 9, step: 0.5 }, playMode: "bounce", playSpeed: 2 }),
  folder, note,
  expression("y=a x", "forest", { folder: "f", lineStyle: "dashed", lineWidth: 4, opacity: 0.5, hidden: true }),
  expression("x^2+y^2<4", "#123abc", { fillOpacity: 0.6 }),
  expression("\\left(1,2\\right)", "oxblood", { pointStyle: "star", pointSize: 6, label: "P", labelAnchor: "below", labelSize: 1.5, labelAngle: 30, labelNoOutline: true, connectPoints: true }),
  expression("\\left(\\cos t,\\sin t\\right)", "ochre", { domain: { min: "0", max: "2\\pi" } }),
  table,
  newImage("data:image/png;base64,AAAA", "pic", 1),
];
const view = { xMin: -4, xMax: 12, yMin: -3, yMax: 5 };
const settings = { ...DEFAULT_SETTINGS, angleMode: "degrees" as const, polarGrid: true, xLabel: "time", firstQuadrant: true, ticker: "a\\to a+1", tickerInterval: 250 };

test("a graph survives Desmos export and the existing import", () => {
  const { state, dropped } = toDesmos({ rows, settings, view, mode: "2d", camera: DEFAULT_CAMERA });
  const back = fromDesmos(JSON.parse(JSON.stringify(state)));
  // The picture is the one thing that cannot travel; everything else comes back in order.
  expect(dropped).toEqual(["1 picture"]);
  expect(back.rows).toHaveLength(rows.length - 1);
  const expr = (i: number) => back.rows[i] as ExpressionRow;
  expect(expr(0)).toMatchObject({ latex: "a=2", color: "prussian", slider: { min: -3, max: 9, step: 0.5 }, playMode: "bounce" });
  expect(expr(0).playSpeed).toBeCloseTo(2);
  expect(back.rows[1]).toMatchObject({ kind: "folder", title: "Pieces", collapsed: true });
  expect(back.rows[2]).toMatchObject({ kind: "note", text: "Hello", folder: back.rows[1].id });
  expect(expr(3)).toMatchObject({ latex: "y=a x", color: "forest", lineStyle: "dashed", lineWidth: 4, opacity: 0.5, hidden: true, folder: back.rows[1].id });
  expect(expr(4)).toMatchObject({ color: "#123abc", fillOpacity: 0.6 });
  expect(expr(5)).toMatchObject({ pointStyle: "star", pointSize: 6, label: "P", labelAnchor: "below", labelSize: 1.5, labelAngle: 30, labelNoOutline: true, connectPoints: true });
  expect(expr(6).domain).toEqual({ min: "0", max: "2\\pi" });
  expect(back.rows[7]).toMatchObject({ kind: "table", columns: [
    { latex: "x_{1}", values: ["1", "2", "3"], hidden: true }, { latex: "y_{1}", values: ["4", "5", "6"], color: "plum", hidden: false }] });
  expect(back.view).toEqual(view);
  expect(back.settings).toMatchObject({ angleMode: "degrees", polarGrid: true, xLabel: "time", firstQuadrant: true, ticker: "a\\to a+1", tickerInterval: 250 });
  expect(back.mode).toBe("2d");
});

test("3D camera and mode round-trip; matrices and conditions are reported, not silently lost", () => {
  const camera = { azimuth: 1.1, elevation: -0.4, zoom: 2 };
  const matrix = expression("A=", "ink", { matrix: { rows: 1, cols: 1, cells: [["1"]] } });
  const shown = expression("y=x", "ink", { showWhen: "a>1" });
  const out = toDesmos({ rows: [matrix, shown], settings: DEFAULT_SETTINGS, mode: "3d", camera });
  expect(out.dropped).toEqual(["1 matrix grid (Desmos has no matrix type)", "1 show-when condition"]);
  const twice = toDesmos({ rows: [matrix, { ...matrix, id: "again" }], settings: DEFAULT_SETTINGS });
  expect(twice.dropped).toEqual(["2 matrix grids (Desmos has no matrix type)"]);
  const back = fromDesmos(JSON.parse(JSON.stringify(out.state)));
  expect(back.mode).toBe("3d");
  expect(back.camera.azimuth).toBeCloseTo(camera.azimuth, 6);
  expect(back.camera.elevation).toBeCloseTo(camera.elevation, 6);
  expect(back.camera.zoom).toBeCloseTo(camera.zoom, 6);
  expect(back.rows).toHaveLength(1);
});

test("the state has the shape Desmos' getState() has", () => {
  const { state } = toDesmos({ rows: [expression("y=x", "ink")], settings: DEFAULT_SETTINGS, view });
  expect(state).toMatchObject({ version: 11, graph: { viewport: { xmin: -4, xmax: 12, ymin: -3, ymax: 5 }, showGrid: true }, expressions: { list: [{ type: "expression", id: "1", latex: "y=x", color: "#000000" }] } });
  expect(new Set((state.expressions as { list: { id: string }[] }).list.map(i => i.id)).size).toBe(1);
});

test("log axes round-trip through real bounds and scale flags", () => {
  const view = { xMin: -2, xMax: 2, yMin: -1, yMax: 1 };
  const out = toDesmos({ rows: [], settings: { ...DEFAULT_SETTINGS, xLog: true, yLog: true }, view });
  expect(out.state.graph).toMatchObject({ xAxisScale: "logarithmic", yAxisScale: "logarithmic", viewport: { xmin: .01, xmax: 100 } });
  expect(out.dropped).toEqual([]);
  const back = fromDesmos(out.state);
  expect(back.settings).toMatchObject({ xLog: true, yLog: true });
  expect(back.view).toEqual(view);
});

test("a table becomes CSV with quoting and TSV that pastes back unchanged", () => {
  const t: TableRow = { ...table, columns: [
    { ...table.columns[0], latex: "x_{1}", values: ["1", "a,b", "say \"hi\"", "", ""] },
    { ...table.columns[1], values: ["4", "", "6"] },
  ] };
  expect(tableToCsv(t)).toBe('x_{1},y_{1}\r\n1,4\r\n"a,b",\r\n"say ""hi""",6\r\n');
  const tsv = tableToTsv(t);
  expect(tsv).toBe("x_{1}\ty_{1}\n1\t4\na,b\t\nsay \"hi\"\t6\n");
  // Pasting the data rows (not the header) into a blank table of the same width restores the values.
  const blank: TableRow = { ...t, columns: t.columns.map(c => ({ ...c, values: [] })) };
  const pasted = pasteTable(blank, 0, 0, tsv.split("\n").slice(1).join("\n"), []);
  expect(pasted.map(c => c.values)).toEqual([["1", "a,b", "say \"hi\""], ["4", "", "6"]]);
});

test("an empty table exports only its headers", () => {
  const t: TableRow = { ...table, columns: table.columns.map(c => ({ ...c, values: ["", ""] })) };
  expect(tableToCsv(t)).toBe("x_{1},y_{1}\r\n");
});

test("decimal commas are written as points, which is all Desmos reads", () => {
  const table: Row = { id: "t", kind: "table", columns: [{ id: "c", latex: "x_1", values: ["3,5"], color: "ink", hidden: false }] };
  const list = (decimalComma: boolean) => (toDesmos({ rows: [expression("a=3,14", "ink"), table], settings: { ...DEFAULT_SETTINGS, decimalComma } }).state.expressions as { list: { latex?: string; columns?: { values: string[] }[] }[] }).list;
  expect([list(true)[0].latex, list(true)[1].columns![0].values]).toEqual(["a=3.14", ["3.5"]]);
  expect(list(false)[0].latex).toBe("a=3,14");
});

test("a slider with default bounds keeps its play mode and speed", () => {
  const rows = [expression("b=1", "ink", { playMode: "bounce", playSpeed: 2 }), expression("c=1", "ink")];
  const back = fromDesmos(toDesmos({ rows, settings: DEFAULT_SETTINGS }).state).rows as ExpressionRow[];
  expect([back[0].playMode, back[0].playSpeed, back[0].slider]).toEqual(["bounce", 2, undefined]);
  expect([back[1].playMode, back[1].playSpeed]).toEqual([undefined, undefined]);
});

test("a table column's mark and size survive the round trip", () => {
  const styled: TableRow = { ...table, columns: table.columns.map((c, i) => i ? { ...c, pointStyle: "square", pointSize: 6 } : c) };
  const back = fromDesmos(toDesmos({ rows: [styled], settings: DEFAULT_SETTINGS, view, mode: "2d", camera: DEFAULT_CAMERA }).state);
  expect(back.rows[0]).toMatchObject({ kind: "table", columns: [{}, { pointStyle: "square", pointSize: 6 }] });
});
