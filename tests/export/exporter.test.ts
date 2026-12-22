import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { captureSequence, exportPNG, exportSVG, inRange, registerPlot, sizeRatio, MAX_EXPORT_PIXELS, SVG_ORDER } from "../../src/graph/exporter";
import { pixelRatio } from "../../src/graph/scale";
import { useGraph } from "../../src/state/store";
import { DEFAULT_SETTINGS, newImage, PROJECTOR_SCALE } from "../../src/state/model";
import type { Layer, Transform } from "../../src/graph/types";

const original = useGraph.getState();
const descriptors = new Map(["document", "getComputedStyle", "Image"].map(k => [k, Object.getOwnPropertyDescriptor(globalThis, k)]));
let blobs: Blob[], names: string[], calls: unknown[], cleanup: (() => void)[];
let objectURL: ReturnType<typeof spyOn>;
const transform: Transform = { cx: 0, cy: 0, sx: 50, sy: 5, width: 800, height: 600, dpr: 1 };
const plot = (layers: Layer[] = [], t = transform) => ({
  canvases: () => [{ width: 1600, height: 1200 }, { width: 1600, height: 1200 }] as HTMLCanvasElement[],
  built: () => ({ layers, graphs: new Map(), pick: { curves: [], points: [], exact: [] } }),
  transform: () => t, paint: () => { calls.push("paint"); },
});
beforeEach(() => {
  blobs = []; names = []; calls = []; cleanup = [];
  useGraph.setState({ ...original, title: "A graph!", settings: { ...DEFAULT_SETTINGS } });
  objectURL = spyOn(URL, "createObjectURL").mockImplementation(blob => { blobs.push(blob as Blob); return "blob:export"; });
  Object.defineProperty(globalThis, "getComputedStyle", { configurable: true, value: () => ({ getPropertyValue: (k: string) => k === "--graph" ? "#ffffff" : "#555555" }) });
  Object.defineProperty(globalThis, "document", { configurable: true, value: { documentElement: {}, createElement: (tag: string) => {
    if (tag === "a") return { download: "", click() { names.push(this.download); } };
    if (tag === "canvas") return { width: 0, height: 0, getContext: () => ({ fillRect() {}, measureText: (text: string) => ({ width: text.length * 6 }), drawImage: (...args: unknown[]) => calls.push(args), save() {}, restore() {}, scale() {}, translate() {}, rotate() {}, set globalAlpha(_v: number) {} }), toBlob: (fn: (blob: Blob) => void) => fn(new Blob(["png"], { type: "image/png" })) };
    throw new Error(`Unexpected element: ${tag}`);
  } } });
});
afterEach(() => {
  cleanup.forEach(fn => fn()); objectURL.mockRestore(); useGraph.setState(original);
  for (const [k, descriptor] of descriptors) {
    if (descriptor) Object.defineProperty(globalThis, k, descriptor); else Reflect.deleteProperty(globalThis, k);
  }
});
const register = (layers: Layer[] = [], t = transform) => cleanup.push(registerPlot(plot(layers, t)));

test("exports do nothing without a registered plot", async () => {
  await exportPNG(); await exportSVG(); expect(blobs).toHaveLength(0);
});
test("PNG freezes and composites a freshly painted frame synchronously", async () => {
  register(); await exportPNG();
  expect(calls[0]).toBe("paint"); expect(calls.filter(c => Array.isArray(c))).toHaveLength(4);
  expect(blobs[0].type).toBe("image/png"); expect(names).toEqual(["A-graph.png"]);
});
test("PNG export reports images that fail decoding", async () => {
  class BrokenImage {
    crossOrigin = "";
    src = "";
    decode() { return Promise.reject(new Error("CORS denied")); }
  }
  Object.defineProperty(globalThis, "Image", { configurable: true, value: BrokenImage });
  const row = newImage("https://remote.example/picture.png", "Remote", 1);
  cleanup.push(registerPlot({ ...plot(), images: () => [{ row, x: 0, y: 0, width: 1, height: 1, angle: 0, opacity: 1 }] }));
  await expect(exportPNG()).resolves.toBe("1 image could not be included in the PNG export.");
  expect(blobs[0].type).toBe("image/png");
});
test("PNG export keeps transform and image placement from the frame requested", async () => {
  let resolveDecode!: () => void;
  class PendingImage {
    crossOrigin = "";
    src = "";
    decode() { return new Promise<void>(resolve => { resolveDecode = resolve; }); }
  }
  Object.defineProperty(globalThis, "Image", { configurable: true, value: PendingImage });
  const row = newImage("https://remote.example/picture.png", "Remote", 1);
  let width = 1;
  let currentTransform = { ...transform };
  const registered = registerPlot({ ...plot(), transform: () => currentTransform,
    images: () => [{ row, x: 0, y: 0, width, height: 1, angle: 0, opacity: 1 }] });
  cleanup.push(registered);
  const pending = exportPNG();
  width = 10; currentTransform = { ...transform, sx: 100 };
  resolveDecode();
  await expect(pending).resolves.toBeNull();
  const imageDraw = calls.find(c => Array.isArray(c) && c[0] instanceof PendingImage) as unknown[];
  expect(imageDraw[3]).toBe(50); // captured width 1 × captured sx 50
});
test("disposing an old plot does not unregister a newer plot", async () => {
  const disposeOld = registerPlot(plot()); const disposeNew = registerPlot(plot());
  disposeOld(); await exportPNG(); expect(blobs).toHaveLength(1);
  disposeNew(); await exportPNG(); expect(blobs).toHaveLength(1);
});
test("SVG uses independent x/y grid spacing for an unlocked aspect ratio", async () => {
  register([], { ...transform, sx: 40 }); await exportSVG();
  const svg = await blobs[0].text();
  expect(svg).toContain('viewBox="0 0 800 600"');
  const gridPath = svg.match(/<path d="([^"]*)" stroke="#555555" stroke-width="1"/)![1];
  const vertical = [...gridPath.matchAll(/M([\d.-]+) 0V600/g)].map(m => Number(m[1]));
  const horizontal = [...gridPath.matchAll(/M0 ([\d.-]+)H800/g)].map(m => Number(m[1]));
  expect(vertical.length).toBeGreaterThan(2); expect(horizontal.length).toBeGreaterThan(2);
  expect(Math.abs(vertical[1] - vertical[0])).toBe(20);
  expect(Math.abs(horizontal[1] - horizontal[0])).toBe(25);
});
test("SVG includes and XML-escapes user axis labels", async () => {
  useGraph.setState({ settings: { ...DEFAULT_SETTINGS, xLabel: 'time <t> & "s"', yLabel: "height > 0" } });
  register(); await exportSVG(); const svg = await blobs[0].text();
  expect(svg).toContain('time &lt;t&gt; &amp; &quot;s&quot;');
  expect(svg).toContain("height &gt; 0");
  expect(svg).not.toContain("time <t>");
});
test("SVG omits custom labels when their corresponding axis is hidden", async () => {
  useGraph.setState({ settings: { ...DEFAULT_SETTINGS, xAxis: false, yAxis: false, xLabel: "time", yLabel: "height" } });
  register(); await exportSVG(); const svg = await blobs[0].text();
  expect(svg).not.toContain(">time</text>"); expect(svg).not.toContain(">height</text>");
});
test("SVG exports dashed strokes, opacity, open points and fills", async () => {
  const color: [number, number, number] = [1, 0, 0];
  register([
    { id: "fill", kind: "fill", triangles: new Float64Array([0, 0, 1, 0, 0, 1]), color, alpha: 0.2 },
    { id: "line", kind: "line", paths: [[{ x: 0, y: 0 }, { x: 1, y: 1 }]], dash: "dashed", width: 2, color, alpha: 0.7 },
    { id: "point", kind: "point", points: [{ x: 1, y: 1 }], size: 4, open: true, color, alpha: 1 },
  ]);
  await exportSVG(); const svg = await blobs[0].text();
  expect(svg).toContain('fill="#ff0000" fill-opacity="0.200"');
  expect(svg).toContain('stroke-opacity="0.7"'); expect(svg).toContain('stroke-dasharray="6 4.4"');
  expect(svg).toContain('r="3" fill="#ffffff" stroke="#ff0000"');
});
test("SVG keeps open point opacity and valid minimum radius, with persistent point labels", async () => {
  const row = { labelSize: 1, labelAnchor: "above-right" as const, labelAngle: 0, labelNoOutline: false };
  const color: [number, number, number] = [1, 0, 0];
  cleanup.push(registerPlot({ ...plot([{ id: "p", kind: "point", points: [{ x: 1, y: 1 }], size: 0.5, open: true, color, alpha: 0.25 }]), labels: () => [{ x: 1, y: 1, text: "P & Q", row }] }));
  await exportSVG(); const svg = await blobs[0].text();
  expect(svg).toContain('r="1" fill="#ffffff" stroke="#ff0000" stroke-width="2" stroke-opacity="0.25"');
  expect(svg).toContain("P &amp; Q"); expect(svg).toContain('stroke="#ffffff" stroke-width="4" paint-order="stroke"');
});
test("SVG never connects stroke paths across an undefined point", async () => {
  register([{ id: "g", kind: "line", paths: [[{ x: 0, y: 0 }, { x: 1, y: 1 }, { x: NaN, y: 0 }, { x: 2, y: 2 }, { x: 3, y: 3 }]], dash: "solid", width: 2, color: [1, 0, 0], alpha: 1 }]);
  await exportSVG(); const svg = await blobs[0].text();
  expect(svg).toContain('M400.00 300.00L450.00 295.00M500.00 290.00L550.00 285.00');
  expect(svg).not.toContain("NaN");
});
test("large-coordinate SVG grids terminate and contain finite geometry", async () => {
  register([], { ...transform, cx: 1e18, cy: 1e18, sx: 0.5, sy: 0.5 });
  await exportSVG(); const svg = await blobs[0].text();
  expect(svg.length).toBeLessThan(100_000); expect(svg).not.toMatch(/NaN|Infinity/);
});
test("SVG places image rows under the graphs, or over them in the foreground, with escaped sources", async () => {
  const row = (id: string, foreground: boolean) => ({ ...newImage('data:image/png;base64,AA"&', id, 1), id, foreground });
  const color: [number, number, number] = [1, 0, 0];
  cleanup.push(registerPlot({
    ...plot([{ id: "l", kind: "line", paths: [[{ x: 0, y: 0 }, { x: 1, y: 1 }]], color, alpha: 1, width: 2, dash: "solid" }]),
    images: () => [
      { row: row("back", false), x: 2, y: 10, width: -4, height: 20, angle: Math.PI / 2, opacity: 0.5 },
      { row: row("front", true), x: 0, y: 0, width: 1, height: 1, angle: 0, opacity: 1 },
    ],
  }));
  await exportSVG(); const svg = await blobs[0].text();
  const back = svg.indexOf('<image href="data:image/png;base64,AA&quot;&amp;" x="-100.00" y="-50.00" width="200.00" height="100.00"');
  const curve = svg.indexOf('stroke="#ff0000"'), front = svg.lastIndexOf("<image");
  expect(back).toBeGreaterThan(0);
  expect(svg).toContain('opacity="0.5" transform="translate(500.00 250.00) rotate(-90.0000) scale(-1 1)"');
  expect(back).toBeLessThan(curve); expect(front).toBeGreaterThan(curve);
});

test("sizeRatio turns a scale or a target width into a device ratio and clamps to the limits", () => {
  const css = { width: 1000, height: 700 };
  expect(sizeRatio(css, { scale: 2 })).toEqual({ ratio: 2, clamped: false });
  expect(sizeRatio(css, { width: 3000 })).toEqual({ ratio: 3, clamped: false });
  expect(sizeRatio(css, {})).toBeNull();
  expect(sizeRatio({ width: 0, height: 0 }, { scale: 2 })).toBeNull();
  const big = sizeRatio(css, { scale: 20 })!;
  expect(big.clamped).toBe(true);
  expect(1000 * big.ratio * 700 * big.ratio).toBeLessThanOrEqual(MAX_EXPORT_PIXELS * 1.0001);
  expect(sizeRatio({ width: 100, height: 100 }, { scale: 1000 })!.ratio).toBeLessThanOrEqual(81.92);
});
test("a scaled PNG paints at the larger ratio and then restores the screen's", async () => {
  const seen: number[] = [], rest: boolean[] = [];
  const before = pixelRatio();
  cleanup.push(registerPlot({ ...plot(), paint: () => { seen.push(pixelRatio()); }, rest: (on) => rest.push(on) }));
  await exportPNG({ scale: 4 });
  expect(seen).toEqual([4, before]);
  expect(rest).toEqual([true, false]);
  expect(pixelRatio()).toBe(before);
  expect(blobs).toHaveLength(1);
});
test("a scaled PNG restores the ratio even when painting throws", async () => {
  const before = pixelRatio();
  cleanup.push(registerPlot({ ...plot(), paint: () => { throw new Error("lost context"); } }));
  await expect(exportPNG({ scale: 2 })).rejects.toThrow("lost context");
  expect(pixelRatio()).toBe(before);
});
test("a scaled PNG says when the size was reduced", async () => {
  register();
  const message = await exportPNG({ scale: 50 });
  expect(message).toContain("The size was reduced");
});
test("a capture sequence holds one ratio for every frame and restores afterwards", async () => {
  const seen: number[] = [];
  cleanup.push(registerPlot({ ...plot(), paint: () => { seen.push(pixelRatio()); } }));
  const before = pixelRatio();
  let info: { width: number; height: number } | undefined;
  await captureSequence({ width: 400 }, async (capture, i) => {
    info = i;
    expect(await capture()).not.toBeNull(); expect(await capture()).not.toBeNull();
  });
  expect(info).toEqual({ width: 400, height: 300, clamped: false });
  expect(seen).toEqual([0.5, 0.5, before]);
  expect(pixelRatio()).toBe(before);
});
test("SVG carries dashes along a colored curve drawn segment by segment", async () => {
  const c: [number, number, number, number] = [1, 0, 0, 1];
  register([{ id: "l", kind: "line", paths: [[{ x: 0, y: 0, c }, { x: 0.1, y: 0, c }, { x: 0.2, y: 0, c }]], color: [0, 0, 0], alpha: 1, width: 2, dash: "dashed", colored: true }]);
  await exportSVG(); const svg = await blobs[0].text();
  expect([...svg.matchAll(/stroke-dashoffset="([\d.]+)"/g)].map(m => Number(m[1]))).toEqual([0, 5]);
});
test("SVG centres point labels on their height, as the screen does", async () => {
  cleanup.push(registerPlot({ ...plot(), labels: () => [{ x: 1, y: 1, text: "P", row: { labelAnchor: "right" as const } }] }));
  await exportSVG(); const svg = await blobs[0].text();
  expect(svg).toMatch(/dominant-baseline="central"[^>]*>P<\/text>/);
});
test("SVG enlarges axis text in projector mode", async () => {
  useGraph.setState({ settings: { ...DEFAULT_SETTINGS, projector: true, xLabel: "time" } });
  register(); await exportSVG(); const svg = await blobs[0].text();
  const sizes = new Set([...svg.matchAll(/font-size="([\d.]+)"/g)].map(m => Number(m[1])));
  expect([...sizes].sort((a, b) => a - b)).toEqual([13 * PROJECTOR_SCALE, 16 * PROJECTOR_SCALE]);
});
test("SVG draws shader layers under every line, as the renderer's passes do", () => {
  expect(SVG_ORDER.implicit).toBeLessThan(SVG_ORDER.line);
  expect(SVG_ORDER.line).toBeLessThan(SVG_ORDER.periodic);
  expect(SVG_ORDER.periodic).toBeLessThan(SVG_ORDER.point);
});
test("export names keep letters of every script", async () => {
  useGraph.setState({ title: "Réseau 図 2/3" });
  register(); await exportPNG();
  expect(names).toEqual(["Réseau-図-23.png"]);
});
test("animation frames keep their first size when the pane is resized", async () => {
  let t = { ...transform }, size = { width: 1600, height: 1200 };
  cleanup.push(registerPlot({ ...plot(), transform: () => t, canvases: () => [{ ...size }] as HTMLCanvasElement[] }));
  const sizes: number[][] = [];
  await captureSequence({ width: 1600 }, async (capture) => {
    const first = (await capture())!; sizes.push([first.width, first.height]);
    t = { ...transform, width: 500 }; size = { width: 1000, height: 1200 };
    const second = (await capture())!; sizes.push([second.width, second.height]);
  });
  expect(sizes).toEqual([[1600, 1200], [1600, 1200]]);
});
test("a unicode-range tells which face draws a character", () => {
  const range = "U+370-3FF, U+2032-2034, U+2212";
  expect([0x3b8, 0x2033, 0x2212, 0x41, 0x2035].map(c => inRange(c, range))).toEqual([true, true, true, false, false]);
  expect(inRange(0x41, "")).toBe(true);
});
