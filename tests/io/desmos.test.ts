import { describe, expect, test } from "bun:test";
import { fromDesmos, readDesmos } from "../../src/io/desmos";
import { buildDocument } from "../../src/engine/document";
import type { ExpressionRow } from "../../src/state/model";

const state = (list: unknown[], graph: unknown = {}) => ({ expressions: { list }, graph });
const expr = (patch = {}) => ({ id: "e", type: "expression", latex: "a=1", ...patch });

describe("Desmos import", () => {
  test("imports the Discretization demo inputs as native 3D instead of its 2D renderer", () => {
    const inputs = { folderId: "inputs" };
    const rows = [
      { type: "text", text: "⟨𝛿ℝ³ ∣ 𝟑𝐃 𝐃𝐢𝐬𝐜𝐫𝐞𝐭𝐢𝐳𝐚𝐭𝐢𝐨𝐧⟩\n- Implicit Space-Curve Reconstruction" },
      { type: "folder", id: "inputs", title: "𝐄𝐪𝐮𝐚𝐭𝐢𝐨𝐧 𝐈𝐧𝐩𝐮𝐭𝐬" },
      { ...inputs, type: "text", text: "𝐈𝐦𝐩𝐥𝐢𝐜𝐢𝐭 𝐢𝐬𝐨𝐬𝐮𝐫𝐟𝐚𝐜𝐞 𝐳𝐞𝐫𝐨 𝐬𝐞𝐭:" },
      expr({ ...inputs, latex: "f=x^2+y^2+z^2-1" }),
      expr({ ...inputs, latex: "#f=x^2+y^2+z^2-4" }),
      expr({ latex: "R_ender=not_supported" }),
    ];
    const imported = fromDesmos(state(rows));
    expect(imported.mode).toBe("3d");
    expect(imported.rows.filter(row => row.kind === "expression").map(row => row.latex)).toEqual(["0=x^2+y^2+z^2-1"]);
    expect(imported.rows.some(row => row.kind === "note" && row.text === "#f=x^2+y^2+z^2-4")).toBe(true);
    const ordinary = fromDesmos(state(rows.slice(1)));
    expect(ordinary.mode).toBe("2d");
    expect(ordinary.rows.some(row => row.kind === "note" && row.text === "#f=x^2+y^2+z^2-4")).toBe(true);

    rows.push(expr({ latex: String.raw`R_{s}=\sqrt{x^2+y^2+z^2}` }));
    rows[3] = expr({ ...inputs, latex: String.raw`f=R_{s}-1` });
    expect(fromDesmos(state(rows)).rows[1]).toMatchObject({ latex: String.raw`0=\left(\sqrt{x^2+y^2+z^2}\right)-1` });

    rows[2].text = "Implicit Space Curve:";
    rows[3] = expr({ ...inputs, latex: String.raw`f=\begin{bmatrix}x^2+y^2-1\\z\end{bmatrix}` });
    const curve = fromDesmos(state(rows));
    expect(curve.mode).toBe("3d");
    expect(curve.rows[1]).toMatchObject({ latex: String.raw`0=\left(x^2+y^2-1\right)\left\{z=0\right\}` });
  });
  test("keeps notes literal, point opacity separate, and a malformed 3D camera finite", () => {
    const text = String.raw`Type \token{A1} here`;
    const imported = fromDesmos(state([
      { type: "text", text }, expr({ latex: String.raw`(\token{A1},2)`, pointOpacity: "0.2", lineOpacity: "0.8" }),
    ], { threeDMode: true, worldRotation3D: Array(9).fill(0) }));
    expect(imported.rows).toMatchObject([{ text }, { latex: "(T_{okenA1},2)", opacity: .8, pointOpacity: .2 }]);
    expect(imported.camera).toMatchObject({ azimuth: -.75, elevation: .5, zoom: 1 });
  });
  test("preserves every supported row type and folder membership, including forward references", () => {
    const imported = fromDesmos(state([
      expr({ folderId: "f", hidden: true, color: "#2D70B3", lineStyle: "DASHED", lineOpacity: "0.5" }),
      { type: "folder", id: "f", title: "Functions", collapsed: true, hidden: true },
      { type: "text", text: "Notes", folderId: "f" },
      { type: "table", columns: [{ latex: "x_1", values: ["1", "", "3"] }, { latex: "y_1", values: ["2", "4", "6"] }] },
      { type: "image", image_url: "ignored" },
    ]));
    expect(imported.rows).toHaveLength(4);
    expect(imported.rows[0]).toMatchObject({ kind: "expression", hidden: true, color: "prussian", lineStyle: "dashed", opacity: 0.5, folder: imported.rows[1].id });
    expect(imported.rows[2]).toMatchObject({ kind: "note", text: "Notes", folder: imported.rows[1].id });
    expect(new Set(imported.rows.map(r => r.id)).size).toBe(4);
    expect(() => buildDocument(imported.rows)).not.toThrow();
  });
  test.each([null, undefined, false, 42, "", {}, { expressions: {} }, { expressions: { list: {} } }])("rejects a non-state cleanly: %j", input => {
    expect(() => fromDesmos(input)).toThrow("expressions list");
  });
  test.each([null, false, 42, "broken", [], { type: "table", columns: null }, { type: "table", columns: {} }, { type: "table", columns: [null, { values: {} }] }].map(value => [value]))("malformed entries do not crash import: %j", input => {
    const imported = fromDesmos(state([input, expr()]));
    expect(imported.rows.some(r => r.kind === "expression" && r.latex === "a=1")).toBe(true);
    expect(() => buildDocument(imported.rows)).not.toThrow();
  });
  test.each([null, "", " ", "invalid", Infinity, NaN])("missing numeric bounds use defaults: %j", value => {
    const imported = fromDesmos(state([expr({ sliderBounds: { min: value, max: value, step: value }, lineWidth: value, lineOpacity: value })]));
    expect(imported.rows[0]).toMatchObject({ slider: { min: -10, max: 10, step: 0 }, lineWidth: 2.5, opacity: 1 });
  });
  test.each([{ min: 5, max: 1, step: 1 }, { min: 1, max: 1, step: -1 }])("invalid slider ranges cannot enter the app: %j", sliderBounds => {
    const row = fromDesmos(state([expr({ sliderBounds })])).rows[0] as ExpressionRow;
    expect(row.slider!.min).toBeLessThan(row.slider!.max);
    expect(row.slider!.step).toBeGreaterThanOrEqual(0);
  });
  test.each([
    { xmin: 2, xmax: 1, ymin: -1, ymax: 1 },
    { xmin: 1, xmax: 1, ymin: -1, ymax: 1 },
    { xmin: null, xmax: 1, ymin: -1, ymax: 1 },
    { xmin: " ", xmax: 1, ymin: -1, ymax: 1 },
    { xmin: -1, xmax: 1, ymin: NaN, ymax: 1 },
  ])("rejects invalid imported viewport: %j", viewport => {
    expect(fromDesmos(state([expr()], { viewport })).view).toBeUndefined();
  });
  test("numeric viewport strings, settings and custom colors survive import", () => {
    const imported = fromDesmos(state([expr({ color: "#abcdef" })], { degreeMode: true, showGrid: false, squareAxes: false, viewport: { xmin: "-2", xmax: "2", ymin: "-3", ymax: "3" } }));
    expect(imported.view).toEqual({ xMin: -2, xMax: 2, yMin: -3, yMax: 3 });
    expect(imported.settings).toMatchObject({ angleMode: "degrees", grid: false, lockAspect: false });
    expect((imported.rows[0] as ExpressionRow).color).toBe("#abcdef");
  });
  test("point, label and slider playback options carry over", () => {
    const [point, slider, plain] = fromDesmos(state([
      expr({ latex: "(1,2)", pointStyle: "STAR", pointSize: "14", points: false, lines: true, fillOpacity: "0.5",
        showLabel: true, label: "", labelSize: "large", labelOrientation: "below_left", labelAngle: "30", suppressTextOutline: true }),
      expr({ latex: "a=1", sliderBounds: { min: "0", max: "5", step: "" }, slider: { loopMode: "PLAY_ONCE", animationPeriod: 2000 } }),
      expr({ latex: "b=1", sliderBounds: { min: "0", max: "5", step: "" } }),
    ])).rows as ExpressionRow[];
    expect(point).toMatchObject({ pointStyle: "star", pointSize: 7, hidePoints: true, connectPoints: true, fillOpacity: 0.5,
      label: "({x}, {y})", labelSize: 1.5, labelAnchor: "below-left", labelAngle: 30, labelNoOutline: true });
    expect(slider).toMatchObject({ playMode: "once", playSpeed: 3 });
    // Desmos plays sliders back and forth by default.
    expect(plain).toMatchObject({ playMode: "bounce" });
    expect(plain.playSpeed).toBe(1.5);
  });
  test("grid and axis settings carry over", () => {
    const data = { ...state([expr()]), graph: { polarMode: true, showXAxis: false, restrictGridToFirstQuadrant: true, userLockedViewport: true, projectorMode: true } };
    expect(fromDesmos(data).settings).toMatchObject({ polarGrid: true, xAxis: false, yAxis: true, firstQuadrant: true, lockViewport: true, projector: true });
  });
  test("the ticker carries over", () => {
    const data = { expressions: { list: [expr()], ticker: { handlerLatex: "a\\to a+1", minStepLatex: "100", open: true } }, graph: {} };
    expect(fromDesmos(data).settings).toMatchObject({ ticker: "a\\to a+1", tickerInterval: 100 });
    expect(fromDesmos(state([expr()])).settings.ticker).toBeNull();
  });
  test("an empty or unsupported graph still leaves an editable expression", () => {
    for (const list of [[], [{ type: "image" }]]) {
      expect(fromDesmos(state(list)).rows[0]).toMatchObject({ kind: "expression", latex: "" });
    }
  });
  test("what an import leaves out is listed, and one with nothing to show is refused", async () => {
    const lost = [{ type: "image" }, { type: "image", image_url: "file:///x.png" }, { type: "hologram" }];
    expect(fromDesmos(state([expr(), ...lost])).skipped).toEqual(["2 pictures without a usable address", "1 item of an unknown type"]);
    expect(fromDesmos(state([expr()])).skipped).toEqual([]);
    await expect(readDesmos(JSON.stringify(state([])))).rejects.toThrow(/empty/);
    await expect(readDesmos(JSON.stringify(state(lost)))).rejects.toThrow(/holds only 2 pictures/);
  });
  test("duplicate external folder IDs cannot create duplicate application row IDs", () => {
    const imported = fromDesmos(state([
      { id: "f", type: "folder", title: "First" }, { id: "f", type: "folder", title: "Second" }, expr({ folderId: "f" }),
    ]));
    expect(new Set(imported.rows.map(r => r.id)).size).toBe(3);
    expect(imported.rows[2].folder).toBe(imported.rows[0].id);
  });
  test("plain state and wrapped JSON import identically without treating note URLs as links", async () => {
    const data = state([{ type: "text", text: "desmos.com/calculator/abc" }, expr()]);
    expect((await readDesmos(JSON.stringify(data))).rows).toHaveLength(2);
    expect((await readDesmos(JSON.stringify({ state: data, title: "Wrapped" }))).title).toBe("Wrapped");
  });
  test.each(["null", "[]", "42", '"text"', "invalid JSON"])('invalid pasted input gives a useful error: %s', async input => {
    await expect(readDesmos(input)).rejects.toThrow(/Desmos|Paste/);
  });
});


test("an imported graph retains axis details, a hidden table, and a non-preset slider period", () => {
  const imported = fromDesmos(state([
    expr({ latex: "a=1", sliderBounds: { min: "-\\pi", max: "\\pi", step: "0" }, slider: { animationPeriod: 4700 } }),
    expr({ latex: "(1,2)", showLabel: true, labelOnHover: true, clickableInfo: { enabled: true, latex: "a\\to2" } }),
    { id: "table", type: "table", hidden: true, columns: [{ latex: "x_1" }, { latex: "y_1" }] },
  ], {
    xAxisNumbers: true, yAxisNumbers: false, xAxisArrowMode: "NONE", yAxisArrowMode: "BOTH",
    xAxisLabel: "Seconds", yAxisLabel: "Meters", xAxisStep: 2, yAxisStep: 3,
  }));
  expect(imported.settings).toMatchObject({
    axisNumbers: true, xAxisNumbers: true, yAxisNumbers: false, xAxisArrowMode: "NONE", yAxisArrowMode: "BOTH",
    xLabel: "Seconds", yLabel: "Meters", xTickStep: "2", yTickStep: "3",
  });
  expect(imported.rows[0]).toMatchObject({ slider: { min: -Math.PI, max: Math.PI, step: 0 }, playSpeed: 6000 / 4700 });
  expect(imported.rows[1]).toMatchObject({ labelOnHover: true, click: "a\\to2" });
  expect(buildDocument(imported.rows).styles.get(`${imported.rows[2].id}#p1`)).toMatchObject({ hidden: true });
});

test("Desmos geometry tokens become ordinary names everywhere they appear", () => {
  const imported = fromDesmos(state([
    expr({ latex: "\\token{2}=\\left(1,2\\right)" }),
    expr({ latex: "\\operatorname{segment}\\left(\\token{2},\\token{a7}\\right)", colorLatex: "\\token{3}" }),
  ]));
  const latex = imported.rows.map(r => (r as ExpressionRow).latex);
  expect(latex).toEqual(["T_{oken2}=\\left(1,2\\right)", "\\operatorname{segment}\\left(T_{oken2},T_{okena7}\\right)"]);
  expect(JSON.stringify(imported.rows)).not.toContain("\\token");
});

describe("links to the Desmos graphing calculator, 3D calculator and Geometry tool", () => {
  // Shaped like the real responses: metadata, a `product`, and the state beside it.
  const responses: Record<string, unknown> = {
    "calculator/abc123": { product: "graphing", state: state([expr({ latex: "y=x^2" })]) },
    "3d/def456": { product: "graphing-3d", title: "Cube", state: state([expr({ latex: "z=x^2+y^2" })], { product: "graphing-3d", threeDMode: true, viewport: { xmin: -5, xmax: 5, ymin: -5, ymax: 5, zmin: -5, zmax: 5 } }) },
    "geometry/ghi789": { product: "geometry-calculator", title: "Triangle", state: state([
      { type: "folder", id: "**dcg_geo_folder**", title: "geometry", secret: true },
      expr({ id: "1", latex: "A=(0,0)", folderId: "**dcg_geo_folder**" }),
      expr({ id: "2", latex: "\\operatorname{segment}(A,(3,4))", folderId: "**dcg_geo_folder**" }),
    ], { product: "geometry-calculator", degreeMode: true, showGrid: false, showXAxis: false, showYAxis: false }) },
  };
  const requested: string[] = [];
  const withFetch = async <T>(run: () => Promise<T>) => {
    const original = globalThis.fetch;
    globalThis.fetch = (async (input: string | URL | Request) => {
      const url = String(input);
      requested.push(url);
      const body = responses[url.replace("https://www.desmos.com/", "")];
      return new Response(JSON.stringify(body ?? null), { status: body ? 200 : 404, headers: { "content-type": "application/json" } });
    }) as typeof fetch;
    try { return await run(); } finally { globalThis.fetch = original; }
  };

  test.each([
    ["https://www.desmos.com/calculator/abc123", "https://www.desmos.com/calculator/abc123"],
    ["desmos.com/3d/def456", "https://www.desmos.com/3d/def456"],
    ["https://www.desmos.com/3D/def456?lang=en", "https://www.desmos.com/3d/def456"],
    ["www.desmos.com/geometry/ghi789#about", "https://www.desmos.com/geometry/ghi789"],
  ])("%s is fetched from %s", async (link, fetched) => {
    requested.length = 0;
    await withFetch(() => readDesmos(link));
    expect(requested).toEqual([fetched]);
  });

  test("a 3D link opens in 3D with its title and camera range", async () => {
    const imported = await withFetch(() => readDesmos("https://www.desmos.com/3d/def456"));
    expect(imported).toMatchObject({ mode: "3d", title: "Cube" });
    expect(imported.view).toBeUndefined();
    expect(imported.camera.zoom).toBeCloseTo(1);
  });

  test("a 3D link opens in 3D even when its state does not say so", async () => {
    responses["3d/plain"] = { state: state([expr({ latex: "z=xy" })]) };
    expect((await withFetch(() => readDesmos("https://www.desmos.com/3d/plain"))).mode).toBe("3d");
  });

  test("a Geometry link keeps degrees, the hidden grid and its construction folder", async () => {
    const imported = await withFetch(() => readDesmos("https://www.desmos.com/geometry/ghi789"));
    expect(imported).toMatchObject({ mode: "2d", title: "Triangle", settings: { angleMode: "degrees", grid: false, xAxis: false, yAxis: false } });
    const folder = imported.rows.find((r) => r.kind === "folder");
    expect(folder).toMatchObject({ title: "Construction" });
    expect(imported.rows.filter((r) => r.kind === "expression").every((r) => r.folder === folder!.id)).toBe(true);
  });

  test("a link with no saved graph says so", async () => {
    await expect(withFetch(() => readDesmos("https://www.desmos.com/geometry/missing1"))).rejects.toThrow(/no saved graph/);
  });
});
