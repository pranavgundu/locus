import { engine } from "../../src/engine/backend";
import { build2D } from "../../src/graph/layers";
import { Renderer2D } from "../../src/graph/renderers/2d";
import { Renderer3D, project } from "../../src/graph/renderers/3d";
import { prepareStrokes } from "../../src/graph/strokes";
import type { SceneResult } from "../../src/engine/scene";
import type { SceneRow } from "../../src/lib/types";
import type { Bounds } from "../../src/engine/viewport";

const origin = { x_min: -10, x_max: 10, y_min: -4, y_max: 4 };
const far = 1e12;
// Check actual GPU pixels along BOTH branches and at the vertex. Merely
// counting on-curve samples missed a high-density wide-zoom disappearance.
const parabolaCoverage = (b: Bounds, vertexX = 0) => (pixels: Uint8Array) => {
  const hit = (x: number, y: number) => {
    const px = (x - b.x_min) / (b.x_max - b.x_min) * 400;
    const py = (y - b.y_min) / (b.y_max - b.y_min) * 200;
    if (px < 2 || px >= 398 || py < 2 || py >= 198) return true;
    for (let j = Math.floor(py) - 2; j <= Math.ceil(py) + 2; j++) for (let i = Math.floor(px) - 2; i <= Math.ceil(px) + 2; i++) {
      if (pixels[(j * 400 + i) * 4 + 3] > 40) return true;
    }
    return false;
  };
  for (let i = 0; i <= 80; i++) {
    const y = Math.max(0, b.y_min) + (b.y_max - Math.max(0, b.y_min)) * i / 80;
    if (!hit(vertexX - Math.sqrt(y), y) || !hit(vertexX + Math.sqrt(y), y)) return false;
  }
  return true;
};
const cases: { name: string; source: string; bounds: Bounds; samples?: number; check?: (pixels: Uint8Array) => boolean }[] = [
  ...[10, 1e6, 1e8, 5e8].map(span => {
    const bounds = { x_min: -span, x_max: span, y_min: -span, y_max: span };
    return { name: `Quadratic at ±${span}, 6000 samples`, source: 'y=x^2', bounds, samples: 6000, check: parabolaCoverage(bounds) };
  }),
  { name: 'Narrow parametric domain between undefined samples', source: '(t,sqrt(0.000001-(t-0.12345)^2))',
    bounds: { x_min: 0.121, x_max: 0.126, y_min: -0.0002, y_max: 0.0012 }, samples: 64 },
  { name: 'Narrow polar domain between undefined samples', source: 'r=sqrt(0.000001-(theta-0.12345)^2)',
    bounds: { x_min: -0.0002, x_max: 0.0012, y_min: -0.0002, y_max: 0.0003 }, samples: 64 },
  { name: 'Floor steps do not draw vertical connectors', source: 'y=floor(x)',
    bounds: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 }, check: p => p[(90 * 400 + 200) * 4 + 3] === 0 },
  { name: 'Sign jump cannot fool a linear midpoint probe', source: 'y=sign(x)',
    bounds: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 }, check: p => p[(100 * 400 + 200) * 4 + 3] === 0 },
  ...['y=x^3', 'y=exp(x)', 'y=ln(x)', 'y=1/x'].map(source => ({ name: `Curve audit: ${source}`, source,
    bounds: { x_min: -10, x_max: 10, y_min: -10, y_max: 10 }, samples: 6000 })),
  { name: 'Quadratic minimum between offscreen probes', source: 'y=(x-50000)^2',
    bounds: { x_min: -5e8, x_max: 5e8, y_min: -5e8, y_max: 5e8 }, samples: 6000,
    check: parabolaCoverage({ x_min: -5e8, x_max: 5e8, y_min: -5e8, y_max: 5e8 }, 50000) },
  { name: 'Quadratic far from the origin', source: 'y=(x-1000000000000)^2',
    bounds: { x_min: far - 10, x_max: far + 10, y_min: -10, y_max: 10 }, samples: 6000,
    check: parabolaCoverage({ x_min: far - 10, x_max: far + 10, y_min: -10, y_max: 10 }, far) },
  { name: "Dense periodic roots stay visible", source: "sin(1000x)=0", bounds: origin, check: p => p.filter((_, i) => i % 4 === 3 && p[i] > 50).length > 70_000 },
  { name: "Defined integral branch survives invalid samples", source: "y=integral(sqrt(t),t,0,x)", bounds: origin },
  { name: "Integral pole preserves the positive branch", source: "y=integral(1/t,t,1,x)", bounds: origin },
  { name: "Narrow semicircle between samples", source: "y=sqrt(0.00000001-(x-0.12345)^2)", bounds: { ...origin, y_min: -0.00002, y_max: 0.00012 } },
  { name: "Shading at coordinates near one trillion", source: "x>1000000000000", bounds: { x_min: far - 2, x_max: far + 2, y_min: far - 2, y_max: far + 2 }, check: p => p[(100 * 400 + 300) * 4 + 3] > 20 && p[(100 * 400 + 100) * 4 + 3] === 0 },
  { name: "Implicit root survives a wide viewport", source: "x^(1/x)=1", bounds: { x_min: -1000, x_max: 6500, y_min: -1500, y_max: 1500 } },
];
// Keep previews without retaining dozens of WebGL contexts (browsers evict
// old contexts at a small fixed limit, invalidating earlier screenshots).
function retainPreview(canvas: HTMLCanvasElement, renderer?: { dispose(): void }) {
  const preview = document.createElement("canvas");
  preview.width = canvas.width; preview.height = canvas.height;
  preview.getContext("2d")!.drawImage(canvas, 0, 0);
  canvas.replaceWith(preview);
  renderer?.dispose();
}
let failures = 0;
for (const c of cases) {
  const section = document.createElement("section"), title = document.createElement("h2"), canvas = document.createElement("canvas");
  title.textContent = c.name; canvas.width = 400; canvas.height = 200;
  section.append(title, canvas); document.querySelector("main")!.append(section);
  let renderer: Renderer2D | undefined;
  try {
    const out = await engine<{ rows: SceneRow[] }>({ operation: "scene", document: { expressions: [{ id: "g", source: c.source }] }, viewport: c.bounds, options: { samples: c.samples ?? 2400, discontinuity_threshold: 8, contour_resolution: 100 } });
    if (out.rows[0].error) throw new Error(out.rows[0].error);
    const result: SceneResult = { rows: new Map(out.rows.map(row => [row.id, row])), bounds: c.bounds, mode: "2d", seq: 1,
      doc: { expressions: [{ id: "g", source: c.source }], regressions: {}, shades: [], colors: {}, labels: {}, tables: [], styles: new Map([["g", { owner: "g", color: "#833d25", hidden: false, lineStyle: "solid", lineWidth: 2.5, opacity: 1 }]]) },
    };
    const layers = build2D(result, []).layers;
    const detail = document.createElement("p");
    detail.textContent = `${out.rows[0].graph?.segments.flat().length ?? 0} curve vertices; ${out.rows[0].graph?.contours.flat().length ?? 0} contour vertices; ${layers.length} layers`;
    section.append(detail);
    renderer = new Renderer2D(canvas);
    const center = { x: (c.bounds.x_min + c.bounds.x_max) / 2, y: (c.bounds.y_min + c.bounds.y_max) / 2 };
    const sx = 400 / (c.bounds.x_max - c.bounds.x_min), sy = 200 / (c.bounds.y_max - c.bounds.y_min);
    const uploaded = layers.flatMap(layer => layer.kind === "line" ? prepareStrokes(layer.paths, c.bounds, sx, sy,
      layer.dash === "solid" ? 0.15 : 0, Math.max(16, layer.width)) : []).reduce((n, path) => n + Math.max(0, path.length - 1), 0);
    detail.textContent += `; ${uploaded} GPU strokes`;
    renderer.setLayers(layers, center, sx, { bounds: c.bounds, sy });
    renderer.draw({ cx: center.x, cy: center.y, sx, sy, width: 400, height: 200, dpr: 1 });
    const gl = canvas.getContext("webgl2")!, pixels = new Uint8Array(400 * 200 * 4);
    gl.readPixels(0, 0, 400, 200, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    if (gl.getError() !== gl.NO_ERROR) throw new Error("WebGL rendering error");
    if (!pixels.some((value, i) => i % 4 === 3 && value > 0) || (c.check && !c.check(pixels))) throw new Error("Expected visible pixels were missing");
    title.textContent += " — PASS"; title.className = "pass";
  } catch (error) {
    failures++; title.textContent += ` — FAIL: ${String(error)}`; title.className = "fail";
  } finally { retainPreview(canvas, renderer); }
}
const threeD = [
  { name: "3D curves and points outside the cube stay hidden", half: 5, sampled: 10, x: 6, visible: false },
  { name: "3D old geometry clips immediately during zoom", half: 2, sampled: 5, x: 3, visible: false },
  { name: "3D huge tails clip before float32 projection", half: 5, sampled: 5, x: 0, visible: true },
];
for (const c of threeD) {
  const section = document.createElement("section"), title = document.createElement("h2"), canvas = document.createElement("canvas");
  title.textContent = c.name; canvas.width = 400; canvas.height = 200;
  section.append(title, canvas); document.querySelector("main")!.append(section);
  let renderer: Renderer3D | undefined;
  try {
    renderer = new Renderer3D(canvas);
    const camera = { azimuth: 0.7, elevation: 0.5, half: c.half, width: 400, height: 200, dpr: 1 };
    renderer.setScene([], [{ id: "curve", paths: [c.visible
      ? [{ x: -1e24, y: 0, z: 0 }, { x: 1e24, y: 0, z: 0 }]
      : [{ x: c.x, y: -2, z: 0 }, { x: c.x, y: 2, z: 0 }]], color: [0, 0, 0], alpha: 1, width: 3 }],
      c.visible ? [] : [{ id: "point", points: [{ x: c.x, y: 0, z: 0 }], color: [0, 0, 0], size: 5 }], c.sampled);
    renderer.draw(camera);
    const gl = canvas.getContext("webgl2")!, pixels = new Uint8Array(400 * 200 * 4);
    gl.readPixels(0, 0, 400, 200, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    if (gl.getError() !== gl.NO_ERROR) throw new Error("WebGL rendering error");
    const ink: { x: number; y: number }[] = [];
    for (let i = 0; i < pixels.length; i += 4) if (pixels[i] < 200) ink.push({ x: i / 4 % 400, y: 199 - Math.floor(i / 4 / 400) });
    if (c.visible) {
      if (ink.length < 20) throw new Error("Crossing segment disappeared");
      const matrix = renderer.matrix(camera);
      const ends = [-c.half, c.half].map(x => project(matrix, { x, y: 0, z: 0 }, c.half, 400, 200));
      if (ink.some(p => p.x < Math.min(...ends.map(e => e.x)) - 6 || p.x > Math.max(...ends.map(e => e.x)) + 6
        || p.y < Math.min(...ends.map(e => e.y)) - 6 || p.y > Math.max(...ends.map(e => e.y)) + 6)) throw new Error("Unclipped tail leaked outside the cube");
    } else if (ink.length) throw new Error(`${ink.length} off-box pixels leaked`);
    title.textContent += " — PASS"; title.className = "pass";
  } catch (error) { failures++; title.textContent += ` — FAIL: ${String(error)}`; title.className = "fail"; }
  retainPreview(canvas, renderer);
}
const count = cases.length + threeD.length;
const status = document.querySelector("#status")!;
status.textContent = failures ? `${failures} of ${count} checks failed` : `All ${count} rendering checks passed`;
status.className = failures ? "fail" : "pass";
