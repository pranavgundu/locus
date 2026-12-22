import { expect, test } from "bun:test";
import { clipGraph, clipPaths, needsRefinement, refineScene, filledStrip } from "../../src/engine/refinement";
import type { GraphOutput, SceneRow } from "../../src/lib/types";

const bounds = { x_min: -10, x_max: 10, y_min: -10, y_max: 10 };
const graph = (quality: "partial" | "complete" = "partial"): GraphOutput => ({
  id: "g", segments: [], contours: [[{ x: -10, y: 0 }, { x: 10, y: 0 }]],
  points: [], inequality_mesh: [], connected_paths: [], polygons: [], polygon_mesh: [],
  boundary_style: null, styled_contours: [], data_plot: null, quality,
});
const row = (g = graph()): SceneRow => ({ id: "g", value: null, error: null, missing: [], graph: g });
const prepared = { rows: [row()], graphs: [{ id: "g", kind: { type: "implicit" } }], context: {} };

test("exact lines bypass preparation and tile sampling", async () => {
  const line = { ...graph("complete"), segments: [[{ x: 1, y: -10 }, { x: 1, y: 10 }]], contours: [] };
  expect(needsRefinement(line)).toBe(false);
  expect(needsRefinement({ ...line, quality: "partial" })).toBe(true);
  expect(needsRefinement(graph("complete"))).toBe(true);
  // An empty numerical preview can still miss a small implicit curve.
  expect(needsRefinement({ ...line, segments: [] })).toBe(true);
  expect(needsRefinement({ ...graph("complete"), periodic_lines: [{ axis: "x", offset: 0, spacing: 1 }] })).toBe(false);
  await refineScene({ prepared, rows: new Map([["g", row(line)]]), bounds, visible: bounds,
    width: 800, height: 600, cancelled: () => false,
    sample: async () => { throw new Error("Exact line was resampled"); },
    publish: () => { throw new Error("Exact line was refined"); },
  });
});

test("tile clipping preserves crossing strokes and clips shading without doubling opacity", () => {
  const tile = { x_min: 0, x_max: 5, y_min: -5, y_max: 5 };
  expect(clipPaths(graph().contours, tile)).toEqual([[{ x: 0, y: 0 }, { x: 5, y: 0 }]]);
  const clipped = clipGraph({ ...graph(), inequality_mesh: [[{ x: -10, y: -10 }, { x: 10, y: -10 }, { x: 0, y: 10 }]] }, tile);
  expect(clipped.inequality_mesh.length).toBeGreaterThan(0);
  for (const p of clipped.inequality_mesh.flat()) {
    expect(p.x).toBeGreaterThanOrEqual(0); expect(p.x).toBeLessThanOrEqual(5);
    expect(p.y).toBeGreaterThanOrEqual(-5); expect(p.y).toBeLessThanOrEqual(5);
  }
});

test("visible partial tiles keep refining after the first work allowance", async () => {
  let calls = 0;
  const updates: Map<string, SceneRow>[] = [];
  await refineScene({ prepared, rows: new Map([["g", row()]]), bounds, visible: bounds,
    width: 800, height: 600, cancelled: () => false,
    sample: async (_, b) => {
      calls++;
      return { rows: [row(graph(b.x_max - b.x_min > 3 ? "partial" : "complete"))] };
    }, publish: rows => updates.push(rows),
  });
  expect(calls).toBeGreaterThan(16);
  expect(updates.length).toBeGreaterThan(4);
  expect(updates.at(-1)!.get("g")!.graph!.quality).toBe("complete");
});

test("work outside the view stays rough and a changed view cancels pending publications", async () => {
  let cancelled = false, calls = 0, published = 0;
  await refineScene({ prepared, rows: new Map([["g", row()]]), bounds,
    visible: { x_min: 1, x_max: 2, y_min: 1, y_max: 2 }, width: 800, height: 600,
    cancelled: () => cancelled,
    sample: async (_, b) => {
      calls++;
      expect(b.x_min).toBeGreaterThanOrEqual(0); expect(b.y_min).toBeGreaterThanOrEqual(0);
      cancelled = true;
      return { rows: [row(graph("complete"))] };
    }, publish: () => published++,
  });
  expect(calls).toBe(1); expect(published).toBe(0);
});

test("a difficult row cannot starve the other visible rows", async () => {
  const other = { ...row(), id: "other", graph: { ...graph(), id: "other" } };
  const order: string[] = [];
  let stopped = false;
  await refineScene({
    prepared: { ...prepared, rows: [...prepared.rows, other], graphs: [...prepared.graphs, { id: "other", kind: { type: "implicit" } }] },
    rows: new Map([["g", row()], ["other", other]]), bounds, visible: bounds,
    width: 800, height: 600, cancelled: () => stopped,
    sample: async (p, _, __, ids) => {
      // Tiles carry the whole plan and select their row by id.
      expect(p.graphs).toHaveLength(2);
      const [id] = ids;
      order.push(id);
      if (id === "other") stopped = true;
      return { rows: [{ ...row(), id, graph: { ...graph(), id } }] };
    }, publish: () => {},
  });
  expect(order.indexOf("other")).toBe(4);
});

test("a tile group publishes only once all four children are in", async () => {
  const release: (() => void)[] = [];
  let stopped = false, publications = 0;
  const task = refineScene({ prepared, rows: new Map([["g", row()]]), bounds, visible: bounds,
    width: 800, height: 600, cancelled: () => stopped, concurrency: 4,
    sample: async () => {
      await new Promise<void>(resolve => release.push(resolve));
      return { rows: [row(graph("complete"))] };
    },
    publish: () => { publications++; stopped = true; },
  });
  expect(release).toHaveLength(4);
  expect(publications).toBe(0);
  release.slice(0, 3).forEach(resolve => resolve());
  await Promise.resolve();
  expect(publications).toBe(0);
  release[3]();
  await new Promise(r => setTimeout(r, 0));
  expect(publications).toBe(1);
  release.forEach(resolve => resolve());
  await task;
  expect(publications).toBe(1);
});


test("subpixel refinement uses a small lattice instead of repeating full tile density", async () => {
  const resolutions: number[] = [];
  await refineScene({ prepared, rows: new Map([["g", row()]]), bounds, visible: bounds,
    width: 32, height: 32, cancelled: () => false,
    sample: async (_, __, resolution) => { resolutions.push(resolution); return { rows: [row(graph("complete"))] }; },
    publish: () => {},
  });
  expect(resolutions).toHaveLength(16);
  expect(resolutions.every(n => n === 8)).toBe(true);
});

const fake = (extra: Partial<Parameters<typeof refineScene>[0]> & { onSample?: (b: typeof bounds) => void; quality?: (b: typeof bounds) => "partial" | "complete" } = {}) => {
  const updates: Map<string, SceneRow>[] = [];
  const calls: typeof bounds[] = [];
  const { onSample, quality, ...rest } = extra;
  const args = { prepared, rows: new Map([["g", row()]]), bounds, visible: bounds, width: 800, height: 600,
    cancelled: () => false,
    sample: async (_: unknown, b: typeof bounds) => {
      calls.push(b); onSample?.(b);
      return { rows: [row(graph(quality ? quality(b) : b.x_max - b.x_min > 3 ? "partial" : "complete"))] };
    },
    publish: (r: Map<string, SceneRow>) => updates.push(r), ...rest } as Parameters<typeof refineScene>[0];
  return { args, updates, calls };
};
const area = (g: GraphOutput) => g.contours.reduce((n, c) => n + Math.abs(c.at(-1)!.x - c[0].x), 0);

test("pool keeps more than four tile jobs in flight and never exceeds the limit", async () => {
  let live = 0, peak = 0;
  const { args } = fake({ concurrency: 8, sample: async (_p, b) => {
    live++; peak = Math.max(peak, live);
    await new Promise(r => setTimeout(r, 1));
    live--;
    return { rows: [row(graph(b.x_max - b.x_min > 3 ? "partial" : "complete"))] };
  } });
  await refineScene(args);
  expect(peak).toBe(8);
});

test("every publication is hole-free: the horizontal contour never loses coverage", async () => {
  // y = 3 lies inside a tile row, not on the y = 0 boundary the quadtree splits at, so one
  // missing tile would shorten the total. Each sample returns the line clipped to nothing else.
  const line = (): GraphOutput => ({ ...graph(), contours: [[{ x: -10, y: 3 }, { x: 10, y: 3 }]] });
  const lineRow = (g: GraphOutput): SceneRow => ({ ...row(g), graph: g });
  const { args, updates } = fake({ concurrency: 6, prepared: { ...prepared, rows: [lineRow(line())] }, rows: new Map([["g", lineRow(line())]]),
    sample: async (_p: unknown, b: typeof bounds) => ({ rows: [lineRow({ ...line(), quality: b.x_max - b.x_min > 3 ? "partial" : "complete" })] }) });
  await refineScene(args);
  expect(updates.length).toBeGreaterThan(1);
  let previous = 0;
  for (const u of updates) {
    const a = area(u.get("g")!.graph!);
    expect(a).toBeGreaterThanOrEqual(previous - 1e-9);
    previous = a;
  }
  expect(previous).toBeCloseTo(20, 9);
});

test("stale generations publish nothing after cancellation", async () => {
  let stopped = false;
  const { args, updates } = fake({ cancelled: () => stopped, concurrency: 4, onSample: () => { stopped = true; } });
  await refineScene(args);
  expect(updates).toHaveLength(0);
});

test("finished tiles are reused by a later generation only with a matching cache key", async () => {
  const p = { ...prepared };
  const first = fake({ prepared: p, cacheKey: "a" });
  await refineScene(first.args);
  const second = fake({ prepared: p, cacheKey: "a" });
  await refineScene(second.args);
  expect(second.calls).toHaveLength(0);
  expect(second.updates.at(-1)!.get("g")!.graph).toEqual(first.updates.at(-1)!.get("g")!.graph);
  const other = fake({ prepared: p, cacheKey: "b" });
  await refineScene(other.args);
  expect(other.calls).toHaveLength(first.calls.length);
  const fresh = fake({ prepared: { ...prepared }, cacheKey: "a" });
  await refineScene(fresh.args);
  expect(fresh.calls).toHaveLength(first.calls.length);
  const none = fake({ prepared: p });
  await refineScene(none.args);
  expect(none.calls).toHaveLength(first.calls.length);
  const resized = fake({ prepared: p, cacheKey: "a", width: 801 });
  await refineScene(resized.args);
  expect(resized.calls.length).toBeGreaterThan(0);
});

test("settled geometry does not depend on completion order", async () => {
  const run = async (delay: (b: typeof bounds) => number) => {
    const { args, updates } = fake({ concurrency: 8, sample: async (_p: unknown, b: typeof bounds) => {
      await new Promise(r => setTimeout(r, delay(b)));
      return { rows: [row({ ...graph(b.x_max - b.x_min > 3 ? "partial" : "complete"),
        contours: [[{ x: b.x_min, y: b.y_min }, { x: b.x_max, y: b.y_min }]] })] };
    } });
    await refineScene(args);
    return updates.at(-1)!.get("g")!.graph!;
  };
  const a = await run(b => (b.x_min + 10) % 3), c = await run(b => 3 - ((b.x_min + 10) % 3));
  expect(a.contours).toEqual(c.contours);
  expect(a.contours.length).toBeGreaterThan(16);
});

test("clipping and merging tiles keep colors aligned with the new triangles", async () => {
  const tile = { x_min: 0, x_max: 5, y_min: -5, y_max: 5 };
  const g = graph("complete");
  g.inequality_mesh = [
    [{ x: -5, y: 0 }, { x: -4, y: 1 }, { x: -3, y: 0 }],
    [{ x: -10, y: -10 }, { x: 10, y: -10 }, { x: 0, y: 10 }],
  ];
  g.inequality_mesh_colors = [[1, 0, 0], [0, 1, 0]];
  const clipped = clipGraph(g, tile);
  expect(clipped.inequality_mesh.length).toBeGreaterThan(1);
  expect(clipped.inequality_mesh_colors).toEqual(clipped.inequality_mesh.map(() => [0, 1, 0]));
  let published = false;
  await refineScene({ prepared, rows: new Map([["g", row(g)]]), bounds, visible: bounds,
    width: 800, height: 600, cancelled: () => false, sample: async () => ({ rows: [row(g)] }),
    publish: rows => {
      const output = rows.get("g")!.graph!;
      expect(output.inequality_mesh_colors?.length).toBe(output.inequality_mesh.length);
      published = true;
    },
  });
  expect(published).toBe(true);
});

const functionPlan = (type: string) => ({ ...prepared, graphs: [{ id: "g", kind: { type } }] });
for (const [type, most] of [["function", 400], ["parametric", 512], ["polar", 512]] as const) test(`a ${type} row that never resolves still finishes`, async () => {
  const unresolved = { ...graph(), contours: [], segments: [[{ x: -10, y: 0 }, { x: 10, y: 0 }]] };
  let calls = 0;
  await refineScene({ prepared: functionPlan(type), rows: new Map([["g", row(unresolved)]]), bounds, visible: bounds, width: 2560, height: 1600,
    cancelled: () => false, sample: async () => { calls++; return { rows: [row(unresolved)] }; }, publish: () => {} });
  expect(calls).toBeGreaterThan(16);
  expect(calls).toBeLessThanOrEqual(most);
});
test("a strip its strokes already fill is not divided further", async () => {
  const strip = { x_min: 0, x_max: 10, y_min: -5, y_max: 5 };
  const wave = (n: number) => [Array.from({ length: n + 1 }, (_, i) => ({ x: i * 10 / n, y: i % 2 ? 1 : -1 }))];
  const filled = filledStrip(wave(400), strip, 100, 100)!;
  expect(filled).toHaveLength(200);
  expect([Math.min(...filled.map(p => p.y)), Math.max(...filled.map(p => p.y))]).toEqual([-1, 1]);
  expect(filledStrip(wave(40), strip, 100, 100)).toBeNull();
  expect(filledStrip([wave(400)[0].slice(0, 200)], strip, 100, 100)).toBeNull();
  const solid = { ...graph(), contours: [], segments: [Array.from({ length: 8001 }, (_, i) => ({ x: -10 + i / 400, y: i % 2 ? 1 : -1 }))] };
  let calls = 0;
  await refineScene({ prepared: functionPlan("function"), rows: new Map([["g", row(solid)]]), bounds, visible: bounds, width: 800, height: 600,
    cancelled: () => false, sample: async () => { calls++; return { rows: [row(solid)] }; }, publish: () => {} });
  expect(calls).toBe(16);
});
