import { afterEach, beforeEach, expect, test } from "bun:test";
import { exportSVG, registerPlot } from "../../src/graph/exporter";
import { useGraph } from "../../src/state/store";
import { DEFAULT_SETTINGS, newImage } from "../../src/state/model";
import type { Transform } from "../../src/graph/types";

const saved = new Map(["document", "getComputedStyle", "fetch", "FileReader"].map(k => [k, Object.getOwnPropertyDescriptor(globalThis, k)]));
const oldState = useGraph.getState();
const t: Transform = { cx: 0, cy: 0, sx: 50, sy: 5, width: 800, height: 600, dpr: 1 };
let cleanup: (() => void)[];
let blobs: Blob[];
let objectUrlDescriptor: PropertyDescriptor | undefined;

beforeEach(() => {
  cleanup = [];
  blobs = [];
  useGraph.setState({ ...oldState, title: "export", settings: { ...DEFAULT_SETTINGS } });
  objectUrlDescriptor = Object.getOwnPropertyDescriptor(URL, "createObjectURL");
  Object.defineProperty(URL, "createObjectURL", { configurable: true, value: (blob: Blob) => { blobs.push(blob); return "blob:export"; } });
  Object.defineProperty(globalThis, "document", { configurable: true, value: {
    documentElement: {},
    createElement: (tag: string) => tag === "a" ? { href: "", download: "", click() {} } : tag === "canvas" ? { getContext: () => ({ measureText: (text: string) => ({ width: text.length * 6 }) }) } : (() => { throw new Error(`Unexpected element: ${tag}`); })(),
  } });
  Object.defineProperty(globalThis, "getComputedStyle", { configurable: true, value: () => ({ getPropertyValue: (key: string) => key === "--graph" ? "#fff" : "#555" }) });
  class DataReader {
    result: string | null = null;
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    readAsDataURL(blob: Blob) {
      void blob.arrayBuffer().then(bytes => {
        const encoded = Buffer.from(bytes).toString("base64");
        this.result = `data:${blob.type};base64,${encoded}`;
        this.onload?.();
      });
    }
  }
  Object.defineProperty(globalThis, "FileReader", { configurable: true, value: DataReader });
});

afterEach(() => {
  cleanup.forEach(dispose => dispose());
  useGraph.setState(oldState);
  for (const [key, descriptor] of saved) {
    if (descriptor) Object.defineProperty(globalThis, key, descriptor);
    else Reflect.deleteProperty(globalThis, key);
  }
  if (objectUrlDescriptor) Object.defineProperty(URL, "createObjectURL", objectUrlDescriptor);
  else Reflect.deleteProperty(URL, "createObjectURL");
});

function registerImage() {
  const row = newImage("https://images.example/picture.png", "Picture", 1);
  cleanup.push(registerPlot({
    canvases: () => [], built: () => ({ layers: [], graphs: new Map(), pick: { curves: [], points: [], exact: [] } }),
    transform: () => t, paint() {}, images: () => [{ row, x: 0, y: 0, width: 1, height: 1, angle: 0, opacity: 1 }],
  }));
}

test("SVG embeds fetched remote image bytes for offline use", async () => {
  registerImage();
  Object.defineProperty(globalThis, "fetch", { configurable: true, value: async () => new Response(new Blob(["png bytes"], { type: "image/png" })) });
  await expect(exportSVG()).resolves.toBeNull();
  const svg = await blobs[0].text();
  expect(svg).toContain('href="data:image/png;base64,cG5nIGJ5dGVz"');
  expect(svg).not.toContain("https://images.example/picture.png");
});

test("SVG reports remote images that cannot be embedded", async () => {
  registerImage();
  Object.defineProperty(globalThis, "fetch", { configurable: true, value: async () => { throw new TypeError("CORS denied"); } });
  await expect(exportSVG()).resolves.toBe("1 image could not be included in the SVG export.");
  expect(await blobs[0].text()).not.toContain("https://images.example/picture.png");
});
