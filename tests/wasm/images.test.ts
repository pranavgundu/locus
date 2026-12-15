import { expect, test } from "bun:test";
import { imageFieldId } from "../../src/engine/document";
import { imagePlacements } from "../../src/graph/images";
import { expression, newImage, type Row } from "../../src/state/model";
import { sceneOf } from "./scene";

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
