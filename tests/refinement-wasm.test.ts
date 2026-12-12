import { expect, test } from "bun:test";
import init, { engine } from "../src/wasm/locus_wasm.js";
import { refineScene } from "../src/engine/refinement";

test("progressive WASM scene fills cotangent branches across the screenshot viewport", async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
  const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));
  const bounds = { x_min: -50, x_max: 430, y_min: -90, y_max: 200 };
  const options = { samples: 600, discontinuity_threshold: 8, contour_resolution: 64 };
  const prepared = call({ operation: "prepare_scene", document: { expressions: [{ id: "g", source: "cot(x)^n+y^n=1" }, { id: "n", source: "n=1" }] } });
  const preview = call({ operation: "sample_scene", prepared, viewport: bounds, options });
  let final = new Map<string, any>(preview.rows.map((r: any) => [r.id, r]));
  let updates = 0, samples = 0;
  await refineScene({ prepared, rows: final, bounds, visible: bounds, width: 1520, height: 875,
    cancelled: () => false,
    sample: async (prepared, viewport, resolution) => {
      if (++samples > 1024) throw new Error("Refinement did not settle after 1024 tiles");
      return call({ operation: "sample_scene", prepared, viewport, options: { ...options, contour_resolution: resolution } });
    },
    publish: rows => { final = rows; updates++; },
  });
  expect(updates).toBeGreaterThan(0);
  expect(final.get("g").graph.quality).toBe("complete");
  const points = final.get("g").graph.contours.flat();
  expect(points.filter((p: any) => p.y > 199.99).length).toBeGreaterThan(130);
  expect(points.filter((p: any) => p.y < -89.99).length).toBeGreaterThan(130);
}, 60000);

test("oscillatory screenshot refines unresolved waves into complete on-curve geometry", async () => {
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
  const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));
  const bounds = { x_min: -50, x_max: 10, y_min: -5, y_max: 30 };
  const options = { samples: 600, discontinuity_threshold: 8, contour_resolution: 64 };
  // An equivalent expression outside the specialized GPU fast path keeps
  // testing the general CPU contour/refinement implementation.
  const prepared = call({ operation: "prepare_scene", document: { expressions: [{ id: "g", source: "sin(x)+sin(y)+(-sin(x*y))=0" }] } });
  const preview = call({ operation: "sample_scene", prepared, viewport: bounds, options });
  expect(preview.rows[0].graph.quality).toBe("partial");
  let final = new Map<string, any>(preview.rows.map((r: any) => [r.id, r]));
  let samples = 0;
  await refineScene({ prepared, rows: final, bounds, visible: bounds, width: 2048, height: 1200,
    cancelled: () => false,
    sample: async (prepared, viewport, resolution) => {
      if (++samples > 256) throw new Error("Refinement did not settle after 256 tiles");
      return call({ operation: "sample_scene", prepared, viewport, options: { ...options, contour_resolution: resolution } });
    }, publish: rows => { final = rows; },
  });
  const g = final.get("g").graph;
  expect(g.quality).toBe("complete");
  const points = g.contours.flat();
  expect(points.length).toBeGreaterThan(1000);
  expect(points.some((p: any) => p.x < -45 && p.y > 25)).toBe(true);
  let residual = 0;
  for (const p of points) residual = Math.max(residual, Math.abs(Math.sin(p.x) + Math.sin(p.y) - Math.sin(p.x * p.y)));
  expect(residual).toBeLessThan(1e-6);
  // Endpoint accuracy alone cannot prevent a chord joining different waves.
  // Every actual stroke must also satisfy the trigonometric phase guard.
  let maxPhase = 0;
  for (const path of g.contours) for (let i = 1; i < path.length; i++) {
    const a = path[i - 1], b = path[i];
    const products = [a.x * a.y, a.x * b.y, b.x * a.y, b.x * b.y];
    maxPhase = Math.max(maxPhase, Math.abs(a.x - b.x), Math.abs(a.y - b.y), Math.max(...products) - Math.min(...products));
  }
  expect(maxPhase).toBeLessThanOrEqual(Math.PI / 2 + 1e-10);
}, 60000);

test("a list of implicit curves zoomed far out is refined across the whole view", async () => {
  // y²/2 − cos x = [..] is one row holding a group of implicit curves. Zoomed out, each curve
  // is far thinner than a lattice cell, so the first pass finds nothing: the group has to be
  // tiled like a single implicit curve, or the curves stop part way across the screen.
  await init({ module_or_path: await Bun.file(new URL("../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
  const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));
  const bounds = { x_min: -335, x_max: 335, y_min: -140, y_max: 205 };
  const options = { samples: 600, discontinuity_threshold: 8, contour_resolution: 32 };
  const prepared = call({ operation: "prepare_scene", latex: true, document: { expressions: [{ id: "g", source: String.raw`\frac{y^{2}}{2}-\cos\left(x\right)=\left[-0.6,0.3,2\right]` }] } });
  expect(prepared.graphs[0].kind.type).toBe("group");
  const preview = call({ operation: "sample_scene", prepared, viewport: bounds, options });
  expect(preview.rows[0].graph.quality).toBe("partial");
  let final = new Map<string, any>(preview.rows.map((r: any) => [r.id, r]));
  let samples = 0;
  await refineScene({ prepared, rows: final, bounds, visible: bounds, width: 1300, height: 670,
    cancelled: () => false,
    sample: async (prepared, viewport, resolution) => {
      if (++samples > 4096) throw new Error("Refinement did not settle after 4096 tiles");
      return call({ operation: "sample_scene", prepared, viewport, options: { ...options, contour_resolution: resolution } });
    },
    publish: rows => { final = rows; },
  });
  const xs = final.get("g").graph.contours.flat().map((p: any) => p.x);
  expect(Math.min(...xs)).toBeLessThan(-330);
  expect(Math.max(...xs)).toBeGreaterThan(330);
}, 60000);
