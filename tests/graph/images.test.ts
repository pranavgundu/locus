import { describe, expect, test } from "bun:test";
import { fromDesmos } from "../../src/io/desmos";
import { validSavedGraph } from "../../src/io/schema";
import { buildDocument, imageFieldId } from "../../src/engine/document";
import { imagePlacements } from "../../src/graph/images";
import { DEFAULT_VIEW, newImage, type ImageRow, type Row } from "../../src/state/model";
import type { SceneRow, Value } from "../../src/lib/types";

const PNG = "data:image/png;base64,iVBORw0KGgo=";
const sceneRow = (id: string, value: Value | null, error: string | null = null): [string, SceneRow] =>
  [id, { id, value, error, graph: null, missing: [] }];

describe("image rows", () => {
  test("a new image is 10 units wide at the origin and keeps the picture's aspect ratio", () => {
    expect(newImage(PNG, "photo", 0.75)).toMatchObject({ kind: "image", center: "\\left(0,0\\right)", width: "10", height: "7.5", angle: "0", opacity: "1", hidden: false });
    expect(newImage(PNG, "broken", NaN).height).toBe("10");
  });

  test("placement fields are evaluated by the engine without being drawn", () => {
    const image: ImageRow = { ...newImage(PNG, "p", 1), id: "img", width: "2a", angle: "" };
    const doc = buildDocument([image]);
    expect(doc.expressions.map(e => e.id)).toEqual(["img#center", "img#width", "img#height", "img#opacity"]);
    expect(doc.expressions.find(e => e.id === "img#width")?.source).toBe("\\left(2a\\right)");
    for (const e of doc.expressions) expect(doc.styles.get(e.id)).toMatchObject({ owner: "img", hidden: true });
  });

  test("placement comes from the engine values; empty fields take Desmos defaults; undefined hides", () => {
    const image: ImageRow = { ...newImage(PNG, "p", 1), id: "img", angle: "" };
    const scene = new Map([
      sceneRow(imageFieldId("img", "center"), { type: "point", value: [1, 2] }),
      sceneRow(imageFieldId("img", "width"), { type: "number", value: -4 }),
      sceneRow(imageFieldId("img", "height"), { type: "number", value: 3 }),
      sceneRow(imageFieldId("img", "opacity"), { type: "number", value: 1.7 }),
    ]);
    expect(imagePlacements([image], scene, false)).toEqual([{ row: image, x: 1, y: 2, width: -4, height: 3, angle: 0, opacity: 1 }]);
    const turned = { ...image, angle: "90" };
    scene.set(...sceneRow(imageFieldId("img", "angle"), { type: "number", value: 90 }));
    expect(imagePlacements([turned], scene, true)[0].angle).toBeCloseTo(Math.PI / 2);
    scene.set(...sceneRow(imageFieldId("img", "width"), { type: "undefined" }));
    expect(imagePlacements([image], scene, false)).toEqual([]);
    expect(imagePlacements([image], undefined, false)).toEqual([]);
  });

  test("hidden images and images in hidden folders are not placed", () => {
    const blank: ImageRow = { ...newImage(PNG, "p", 1), id: "img", center: "", width: "", height: "", angle: "", opacity: "" };
    expect(imagePlacements([blank], new Map(), false)).toHaveLength(1);
    expect(imagePlacements([{ ...blank, hidden: true }], new Map(), false)).toEqual([]);
    const rows: Row[] = [{ id: "f", kind: "folder", title: "F", collapsed: false, hidden: true }, { ...blank, folder: "f" }];
    expect(imagePlacements(rows, new Map(), false)).toEqual([]);
  });

  test("saved graphs keep image rows and refuse non-image sources", () => {
    const graph = (src: string) => ({ title: "t", view: DEFAULT_VIEW, rows: [{ ...newImage(PNG, "p", 1), src }] });
    expect(validSavedGraph(graph(PNG))).toBe(true);
    expect(validSavedGraph(graph("https://example.com/a.png"))).toBe(true);
    expect(validSavedGraph(graph("javascript:alert(1)"))).toBe(false);
    expect(validSavedGraph(graph("data:text/html;base64,PGI+"))).toBe(false);
  });

  test("Desmos images import with their placement expressions", () => {
    const imported = fromDesmos({ expressions: { list: [{
      type: "image", id: "3", image_url: "https://saved-work.desmos.com/calc-images/x.png", name: "map",
      center: "\\left(a,1\\right)", width: "4", height: "\\frac{3}{2}", angle: "\\pi", opacity: "0.5", foreground: true,
    }, { type: "image", image_url: "javascript:void 0" }] } });
    expect(imported.rows).toHaveLength(1);
    expect(imported.rows[0]).toMatchObject({
      kind: "image", name: "map", center: "\\left(a,1\\right)", width: "4", height: "\\frac{3}{2}", angle: "\\pi", opacity: "0.5", foreground: true, hidden: false,
    });
  });
});
