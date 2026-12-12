import { beforeAll, expect, test } from "bun:test";
import type { SceneResult } from "../src/engine/scene";
import { buildDocument } from "../src/engine/document";
import { build2D } from "../src/graph/layers";
import type { SceneRow } from "../src/lib/types";
import { expression } from "../src/state/model";
import init, { engine } from "../src/wasm/locus_wasm.js";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});

test("joining point lists preserves holes from evaluation to rendering", () => {
  const row = expression("[(0,0),(1,1),(2,0/0),(3,3),(4,4)]", "#123456", { id: "gap" });
  const doc = buildDocument([row]);
  const bounds = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
  const result = JSON.parse(engine(JSON.stringify({ operation: "scene", latex: true, viewport: bounds, document: { expressions: doc.expressions } })));
  expect(result.error).toBeUndefined();
  const rows = new Map<string, SceneRow>(result.rows.map((r: SceneRow) => [r.id, r]));
  expect(rows.get(row.id)?.error).toBeNull();
  const scene: SceneResult = { doc, rows, bounds, mode: "2d", seq: 1 };
  const drawnLines = () => build2D(scene, []).layers.filter(layer => layer.kind === "line");
  expect(build2D(scene, []).pick.points).toHaveLength(4);
  expect(drawnLines()).toHaveLength(0);
  doc.styles.get(row.id)!.connectPoints = true;
  expect(drawnLines().flatMap(line => line.paths)).toEqual([
    [{ x: 0, y: 0 }, { x: 1, y: 1 }],
    [{ x: 3, y: 3 }, { x: 4, y: 4 }],
  ]);
});
