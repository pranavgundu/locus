import { expect, spyOn, test } from "bun:test";
import { exportAnimation } from "../../src/graph/animate";
import { registerPlot } from "../../src/graph/exporter";
import { useGraph } from "../../src/state/store";

test("a GIF asked for above 50 fps still lasts the time asked for", async () => {
  const original = useGraph.getState();
  const saved = new Map(["document", "requestAnimationFrame"].map(k => [k, Object.getOwnPropertyDescriptor(globalThis, k)]));
  let file: Blob | undefined;
  const url = spyOn(URL, "createObjectURL").mockImplementation(blob => { file = blob as Blob; return "blob:gif"; });
  const context = { drawImage() {}, save() {}, restore() {}, scale() {}, getImageData: () => ({ data: new Uint8ClampedArray(16) }) };
  Object.defineProperty(globalThis, "document", { configurable: true, value: { documentElement: {},
    createElement: () => ({ width: 0, height: 0, getContext: () => context, click() {} }) } });
  Object.defineProperty(globalThis, "requestAnimationFrame", { configurable: true, value: (fn: () => void) => setTimeout(fn, 0) });
  const unregister = registerPlot({ canvases: () => [{ width: 2, height: 2 }] as HTMLCanvasElement[], built: () => null,
    transform: () => ({ cx: 0, cy: 0, sx: 1, sy: 1, width: 2, height: 2, dpr: 1 }), paint: () => {} });
  try {
    useGraph.setState({ rows: [{ id: "a", kind: "expression", latex: "a=0", color: "ink", hidden: false, lineStyle: "solid", lineWidth: 2, opacity: 1 }] });
    await exportAnimation({ id: "a", fps: 60, seconds: 1, width: 2, format: "gif", loop: false });
    const gif = new Uint8Array(await file!.arrayBuffer());
    let centiseconds = 0;
    for (let i = 0; i + 5 < gif.length; i++)
      if (gif[i] === 0x21 && gif[i + 1] === 0xf9 && gif[i + 2] === 4) centiseconds += gif[i + 4] | (gif[i + 5] << 8);
    expect(centiseconds).toBe(100);
  } finally {
    unregister(); url.mockRestore(); useGraph.setState(original);
    for (const [k, descriptor] of saved) {
      if (descriptor) Object.defineProperty(globalThis, k, descriptor); else Reflect.deleteProperty(globalThis, k);
    }
  }
});
