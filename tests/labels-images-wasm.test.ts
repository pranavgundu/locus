import { beforeAll, expect, test } from "bun:test";
import { buildDocument, imageFieldId } from "../src/engine/document";
import { imagePlacements } from "../src/graph/images";
import { expression, newImage, type Row } from "../src/state/model";
import type { SceneRow } from "../src/lib/types";
import init, { engine } from "../src/wasm/locus_wasm.js";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});
const call = (request: unknown) => {
  const out = JSON.parse(engine(JSON.stringify(request)));
  if (out.error) throw new Error(out.error);
  return out;
};
const sceneOf = (rows: Row[]) => {
  const doc = buildDocument(rows);
  const document = {
    expressions: doc.expressions, labels: doc.labels,
    hidden_graphs: [...doc.styles].filter(([, s]) => s.hidden).map(([id]) => id),
  };
  const viewport = { x_min: -10, x_max: 10, y_min: -10, y_max: 10 };
  const options = { samples: 81, contour_resolution: 16, discontinuity_threshold: 8 };
  // Both the one-shot scene and the split prepare → sample path the worker pool uses.
  const whole = call({ operation: "scene", latex: true, document, viewport, options });
  const prepared = call({ operation: "prepare_scene", latex: true, document });
  const sampled = call({ operation: "sample_scene", prepared, viewport, options });
  for (const s of [whole, sampled]) expect(s.rows.map((r: SceneRow) => r.labels ?? null)).toEqual(whole.rows.map((r: SceneRow) => r.labels ?? null));
  return new Map<string, SceneRow>(whole.rows.map((r: SceneRow) => [r.id, r]));
};

test("dynamic point labels resolve LaTeX interpolations, pairing list values with their points", () => {
  const rows: Row[] = [
    { ...expression("a=3", "ink"), id: "a" },
    { ...expression("L=\\left[1,2,3\\right]", "ink"), id: "l" },
    { ...expression("\\left(L,L^{2}\\right)", "ink"), id: "p", label: "L=${L} of ${\\operatorname{total}\\left(L\\right)}" },
    { ...expression("\\left(a,0\\right)", "ink"), id: "q", label: "half a is ${\\frac{a}{2}:.1f}" },
    { ...expression("\\left(1,1\\right)", "ink"), id: "plain", label: "({x}, {y})" },
  ];
  const scene = sceneOf(rows);
  expect(scene.get("p")?.labels).toEqual([
    { x: 1, y: 1, text: "L=1 of 6" }, { x: 2, y: 4, text: "L=2 of 6" }, { x: 3, y: 9, text: "L=3 of 6" },
  ]);
  expect(scene.get("q")?.labels).toEqual([{ x: 3, y: 0, text: "half a is 1.5" }]);
  // Coordinate-only templates stay on the fast frontend path.
  expect(scene.get("plain")?.labels).toBeUndefined();
});

test("image placement fields follow sliders and are not drawn", () => {
  const rows: Row[] = [
    { ...expression("a=2", "ink"), id: "a" },
    { ...newImage("data:image/png;base64,iVBORw0KGgo=", "p", 1), id: "img", center: "\\left(a,-a\\right)", width: "3a", height: "\\frac{a}{4}", angle: "\\pi" },
  ];
  const scene = sceneOf(rows);
  expect(scene.get(imageFieldId("img", "center"))?.graph ?? null).toBeNull();
  const [placed] = imagePlacements(rows, scene, false);
  expect(placed).toMatchObject({ x: 2, y: -2, width: 6, height: 0.5, opacity: 1 });
  expect(placed.angle).toBeCloseTo(Math.PI);
});


test("image placement fields can read notebook names without declaring them", () => {
  const image = { ...newImage("data:image/png;base64,AA==", "image", 1), width: "a=7", height: "2b" };
  const b = expression("b=4", "ink");
  const ref = expression("a+1", "ink");
  const rows = sceneOf([image, b, ref]);
  expect(rows.get(ref.id)?.missing).toContain("a");
  expect(rows.get(imageFieldId(image.id, "height"))?.value).toEqual({ type: "number", value: 8 });
  expect(imagePlacements([image, b, ref], rows, false)).toEqual([]);
});
