import { expect, test } from "bun:test";
import { resolveKeyPoints } from "../../src/engine/features";
import type { GraphOutput, SceneRow } from "../../src/lib/types";
import { importantPoints, type GraphPoint } from "../../src/lib/points";

const bounds = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
const graph = (segments: GraphOutput["segments"] = []): GraphOutput => ({ id: "g", segments, contours: [], styled_contours: [], points: [], connected_paths: [], polygons: [], polygon_mesh: [], inequality_mesh: [], data_plot: null, boundary_style: null });
const parabola = () => graph([Array.from({ length: 101 }, (_, i) => { const x = -2 + i * 0.04; return { x, y: (x - 0.37) ** 2 }; })]);
const deferred = <T>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
};
const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };

test("own points and their exact coordinates publish before slow feature geometry finishes", async () => {
  const sample = deferred<SceneRow[]>(), publications: GraphPoint[][] = [];
  const task = resolveKeyPoints({ graphs: new Map([["g", parabola()]]), mine: ["g"], others: [], bounds,
    sample: () => sample.promise, refine: async queries => queries.map(q => q.kind === "minimum" ? { x: 0.37, y: 0 } : null),
    publish: points => publications.push(points), cancelled: () => false, yield: async () => {},
  });
  expect(publications[0].some(p => p.kind === "minimum")).toBe(true);
  await tick();
  expect(publications.at(-1)?.find(p => p.kind === "minimum")).toMatchObject({ x: 0.37, y: 0 });
  sample.resolve([]); await task;
});

test("a sparse shader preview can discover features independently of scene tile completion", async () => {
  const publications: GraphPoint[][] = [];
  await resolveKeyPoints({ graphs: new Map([["g", graph()]]), mine: ["g"], others: [], bounds,
    sample: async () => [{ id: "g", graph: parabola(), error: null, value: null, missing: [] }],
    refine: async () => null, publish: points => publications.push(points), cancelled: () => false, yield: async () => {},
  });
  // The shader preview has no candidates; nothing empty is published over the
  // previous run's points before the sampled geometry finds the minimum.
  expect(publications.every(points => points.length > 0)).toBe(true);
  expect(publications.at(-1)?.some(p => p.kind === "minimum")).toBe(true);
});

test("a run that finds no features still answers with an empty list once it is done", async () => {
  const publications: GraphPoint[][] = [];
  await resolveKeyPoints({ graphs: new Map([["g", graph()]]), mine: ["g"], others: [], bounds,
    sample: async () => [], refine: async () => null, publish: points => publications.push(points), cancelled: () => false, yield: async () => {},
  });
  expect(publications).toEqual([[]]);
});

test("selection/view changes cancel every late publication", async () => {
  const sample = deferred<SceneRow[]>(), refine = deferred<({ x: number; y: number } | null)[] | null>();
  const publications: GraphPoint[][] = []; let cancelled = false;
  const task = resolveKeyPoints({ graphs: new Map([["g", parabola()]]), mine: ["g"], others: [], bounds,
    sample: () => sample.promise, refine: () => refine.promise,
    publish: points => publications.push(points), cancelled: () => cancelled, yield: async () => {},
  });
  cancelled = true;
  refine.resolve(null); sample.resolve([{ id: "g", graph: parabola(), error: null, value: null, missing: [] }]);
  await task;
  expect(publications).toHaveLength(1);
});

test("own points appear before intersection work, which yields between curve pairs", async () => {
  let yields = 0; const publications: GraphPoint[][] = [];
  const other = { ...graph([[{ x: -5, y: 1 }, { x: 5, y: 1 }]]), id: "h" };
  await resolveKeyPoints({ graphs: new Map([["g", parabola()], ["h", other]]), mine: ["g"], others: ["h"], bounds,
    sample: async () => [], refine: async () => null, publish: points => publications.push(points), cancelled: () => false,
    yield: async () => { expect(publications.at(-1)?.some(p => p.kind === "minimum")).toBe(true); yields++; },
  });
  expect(yields).toBe(1);
  const crossings = publications.at(-1)!.filter(p => p.kind === "intersection");
  expect(crossings).toHaveLength(2);
  expect(crossings.map(p => p.x).sort((a, b) => a - b)[0]).toBeCloseTo(-0.63, 2);
});

test("implicit candidates stay hidden until equation refinement confirms them", async () => {
  const implicit = { ...graph(), contours: [[{ x: -2, y: -1 }, { x: 2, y: 1 }]] };
  const exact = deferred<({ x: number; y: number } | null)[] | null>();
  const publications: GraphPoint[][] = [];
  const task = resolveKeyPoints({ graphs: new Map([["g", implicit]]), mine: ["g"], others: [], bounds,
    sample: async () => [], refine: () => exact.promise,
    publish: points => publications.push(points), cancelled: () => false, yield: async () => {},
  });
  // Unconfirmed candidates are never shown, and no empty list replaces the
  // points already on screen while confirmation is pending.
  await Promise.resolve();
  expect(publications).toEqual([]);
  exact.resolve([{ x: 0, y: 0 }, { x: 0, y: 0 }]);
  await task;
  // Both axis intercepts at the origin share one marker.
  expect(publications.at(-1)).toHaveLength(1);
  expect(publications.at(-1)![0]).toMatchObject({ x: 0, y: 0 });
});

test("failed implicit confirmation suppresses approximate and false turning points", async () => {
  const implicit = { ...parabola(), contours: parabola().segments, segments: [] };
  const publications: GraphPoint[][] = [];
  await resolveKeyPoints({ graphs: new Map([["g", implicit]]), mine: ["g"], others: [], bounds,
    sample: async () => [], refine: async queries => queries.map(() => null),
    publish: points => publications.push(points), cancelled: () => false, yield: async () => {},
  });
  expect(publications.every(points => points.length === 0)).toBe(true);
});

test("coincident confirmed cusp and intercept markers prefer the intercept label", async () => {
  const publications: GraphPoint[][] = [];
  await resolveKeyPoints({ graphs: new Map([["g", parabola()]]), mine: ["g"], others: [], bounds,
    sample: async () => [],
    refine: async queries => queries.map(q => q.kind === "minimum" || q.kind === "root" ? { x: 0.37, y: 0 } : null),
    publish: points => publications.push(points), cancelled: () => false, yield: async () => {},
  });
  const coincident = publications.at(-1)!.filter(p => Math.hypot(p.x-0.37, p.y) < 1e-10);
  expect(coincident).toHaveLength(1);
  expect(coincident[0].kind).toBe("x-intercept");
});

test("unsupported point refinement and failed sampling keep usable preview points", async () => {
  const publications: GraphPoint[][] = [];
  await resolveKeyPoints({ graphs: new Map([["g", parabola()]]), mine: ["g"], others: [], bounds,
    sample: async () => { throw new Error("sampling failed"); }, refine: async () => { throw new Error("unsupported"); },
    publish: points => publications.push(points), cancelled: () => false, yield: async () => {},
  });
  expect(publications.at(-1)?.find(p => p.kind === "minimum")?.x).toBeCloseTo(0.37, 9);
});

test("intersections with many curves are confirmed in batches, not one round trip per curve", async () => {
  const lines = Array.from({ length: 12 }, (_, k) => [`h${k}`, { ...graph([[{ x: -5, y: 0.5 + k / 4 }, { x: 5, y: 0.5 + k / 4 }]]), id: `h${k}` }] as const);
  let yields = 0, intersectionRequests = 0;
  const publications: GraphPoint[][] = [];
  await resolveKeyPoints({ graphs: new Map([["g", parabola()], ...lines]), mine: ["g"], others: lines.map(([id]) => id), bounds,
    sample: async () => [],
    refine: async queries => { if (queries.some(q => q.kind === "intersection")) intersectionRequests++; return queries.map(q => ({ x: q.x, y: q.y ?? 0 })); },
    publish: points => publications.push(points), cancelled: () => false, yield: async () => { yields++; },
  });
  const crossings = publications.at(-1)!.filter(p => p.kind === "intersection");
  expect(new Set(crossings.map(p => p.ids[1])).size).toBe(12);
  // Same crossings, in the same order, as finding them one curve pair at a time.
  const expected = lines.flatMap(([id, line]) => importantPoints(new Map([["g", parabola()], [id, line]]),
    ["g", id].map(i => ({ id: i, kind: "expression", hidden: false }) as never), bounds).points.filter(p => p.kind === "intersection"));
  expect(crossings.map(p => [p.ids.join(), p.x, p.y])).toEqual(expected.map(p => [p.ids.join(), p.x, p.y]));
  expect(intersectionRequests).toBeLessThan(12);
  expect(yields).toBeLessThan(12);
});
