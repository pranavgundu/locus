// The guide's example gallery (src/guide/examples.ts): every example must open without errors
// and draw something, so an engine change that breaks one fails here instead of in the guide.
import { beforeAll, describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { buildDocument } from "../src/engine/document";
import { EXAMPLES, GROUPS, exampleById, exampleDocument } from "../src/guide/examples";
import type { SceneRow } from "../src/lib/types";
import init, { engine } from "../src/wasm/locus_wasm.js";

beforeAll(async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
});

/** The request scene sync sends for a document (src/engine/scene.ts). */
function scene(example: (typeof EXAMPLES)[number]) {
  const doc = exampleDocument(example);
  const built = buildDocument(doc.rows);
  const half = 5 / doc.camera.zoom;
  const view = doc.view ?? { xMin: -10, xMax: 10, yMin: -7, yMax: 7 };
  const viewport = doc.mode === "3d"
    ? { x_min: -half, x_max: half, y_min: -half, y_max: half }
    : { x_min: view.xMin, x_max: view.xMax, y_min: view.yMin, y_max: view.yMax };
  const document = {
    expressions: built.expressions, angle_mode: doc.settings.angleMode, complex_mode: doc.settings.complex,
    hidden_graphs: [...built.styles].filter(([, s]) => s.hidden).map(([id]) => id),
    ...(Object.keys(built.regressions).length ? { regressions: built.regressions } : {}),
    ...(Object.keys(built.colors).length ? { colors: built.colors } : {}),
    ...(doc.mode === "3d" ? { three_d: true } : {}),
  };
  const out = JSON.parse(engine(JSON.stringify({ operation: "scene", latex: true, document, viewport, options: { samples: 400, contour_resolution: 32 } })));
  if (out.error) throw new Error(out.error);
  return out.rows as SceneRow[];
}

/** Whether a graph has any geometry at all. */
const draws = (row: SceneRow) => Object.values(row.graph ?? {}).some((v) => Array.isArray(v) && v.length > 0);

describe("example gallery", () => {
  test("ids are unique, groups are known, and each has thumbnails", () => {
    expect(new Set(EXAMPLES.map((e) => e.id)).size).toBe(EXAMPLES.length);
    for (const e of EXAMPLES) {
      if (e.group) expect(GROUPS).toContain(e.group);
      expect(exampleById(e.id)).toBe(e);
      for (const theme of ["light", "dark"]) expect(existsSync(new URL(`../public/gallery/${e.id}-${theme}.webp`, import.meta.url))).toBe(true);
    }
    expect(exampleById("no-such-example")).toBeNull();
  });

  test("each example has one place in the guide, and every section slot has examples", async () => {
    // Each guide page (site/src/content/docs) shows its examples with <Examples section="…" />.
    const pages = new Bun.Glob("*.mdx").scanSync({ cwd: new URL("../site/src/content/docs/", import.meta.url).pathname, absolute: true });
    const guide = (await Promise.all([...pages].map((page) => Bun.file(page).text()))).join("\n");
    const slots = [...guide.matchAll(/<Examples section="([a-z]+)" \/>/g)].map((m) => m[1]);
    expect(guide).toContain("<Examples gallery />");
    for (const e of EXAMPLES) {
      expect(Boolean(e.group) !== Boolean(e.section)).toBe(true);
      if (e.section) expect(slots).toContain(e.section);
    }
    expect(new Set(slots).size).toBe(slots.length);
    for (const slot of slots) expect(EXAMPLES.some((e) => e.section === slot)).toBe(true);
  });

  for (const example of EXAMPLES) test(`${example.id} opens without errors and draws`, () => {
    const rows = scene(example);
    expect(rows.filter((r) => r.error).map((r) => `${r.id}: ${r.error}`)).toEqual([]);
    expect(rows.some(draws)).toBe(true);
    // Fits converge, so the guide never shows a "did not converge" warning.
    for (const r of rows) if (r.regression) expect(r.regression.converged).toBe(true);
  });
});
