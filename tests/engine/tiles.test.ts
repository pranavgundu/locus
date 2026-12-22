import { expect, test } from "bun:test";
import { PAN_TILES, panTilesEnabled, levelFor, tileSize, tileBounds, coverTiles, orderTiles, mergePaths, composeRows, clipRows, unionBounds, tileSamples, MAX_TILES } from "../../src/engine/tiles";
import type { SceneRow } from "../../src/lib/types";

test("tiling is off by default", () => {
  expect(PAN_TILES).toBe(false);
  expect(panTilesEnabled()).toBe(false);
});

test("tile bounds abut and scale by half octaves", () => {
  expect(tileSize(0)).toBe(1);
  expect(tileSize(2)).toBeCloseTo(2);
  const a = tileBounds({ level: 4, i: 0, j: 0 }), b = tileBounds({ level: 4, i: 1, j: 0 });
  expect(a.x_max).toBe(b.x_min);
  expect(tileBounds({ level: 0, i: -1, j: 2 })).toEqual({ x_min: -1, x_max: 0, y_min: 2, y_max: 3 });
});

test("cover contains the region plus a ring, and respects the cap", () => {
  const b = { x_min: -0.5, x_max: 2.5, y_min: 0.2, y_max: 0.8 };
  const bare = coverTiles(b, 0, 0)!;
  expect(bare.length).toBe(4);
  const ringed = coverTiles(b, 0, 1)!;
  expect(ringed.length).toBe(6 * 3);
  const u = unionBounds(ringed);
  expect(u.x_min).toBeLessThanOrEqual(b.x_min); expect(u.x_max).toBeGreaterThanOrEqual(b.x_max);
  expect(u.y_min).toBeLessThanOrEqual(b.y_min); expect(u.y_max).toBeGreaterThanOrEqual(b.y_max);
  // Panning by less than a tile changes the set only at the edge.
  const moved = coverTiles({ ...b, x_min: b.x_min + 0.1, x_max: b.x_max + 0.1 }, 0, 1)!;
  expect(moved.filter(t => ringed.some(r => r.i === t.i && r.j === t.j)).length).toBeGreaterThanOrEqual(ringed.length - 3);
  expect(coverTiles({ x_min: 0, x_max: 1000, y_min: 0, y_max: 1000 }, 0)).toBeNull();
  expect(coverTiles({ x_min: 0, x_max: NaN, y_min: 0, y_max: 1 }, 0)).toBeNull();
  expect(coverTiles(b, 0, 1, 14)).toBeNull();
  expect(MAX_TILES).toBeGreaterThan(9);
});

test("level quantisation is stable around boundaries", () => {
  const boundary = 2 ** 0.25; // exact = 0.5, between levels 0 and 1
  const first = levelFor(boundary * 0.999);
  // Hovering around the boundary with the previous level fed back never flips.
  let level = first;
  for (let k = 0; k < 40; k++) level = levelFor(boundary * (1 + 0.02 * Math.sin(k)), level);
  expect(level).toBe(first);
  // A real zoom still moves it.
  expect(levelFor(8, level)).toBe(6);
  expect(levelFor(1)).toBe(0);
});

test("ordering favours tiles ahead in the pan direction, deterministically", () => {
  const tiles = coverTiles({ x_min: -2, x_max: 2, y_min: -2, y_max: 2 }, 0, 0)!;
  const right = orderTiles(tiles, { x: 0, y: 0 }, { x: 1, y: 0 }, 4);
  expect(right[0].i).toBeGreaterThanOrEqual(1);
  expect(orderTiles(tiles, { x: 0, y: 0 }, { x: 1, y: 0 }, 4)).toEqual(right);
  expect(orderTiles(tiles, { x: 0, y: 0 }, { x: 0, y: 0 }, 4).length).toBe(tiles.length);
  expect(tileSamples(2400)).toBe(1600);
});

const P = (x: number, y: number) => ({ x, y });

test("seam merge joins coincident endpoints and drops the duplicate", () => {
  const left = [P(0, 0), P(0.5, 1), P(1, 2)], right = [P(1, 2 + 1e-9), P(1.5, 3), P(2, 4)];
  const merged = mergePaths([left, right], 1e-6);
  expect(merged.length).toBe(1);
  expect(merged[0].map(p => p.x)).toEqual([0, 0.5, 1, 1.5, 2]);
  // Reversed neighbour and head join.
  const m2 = mergePaths([right.slice().reverse(), left.slice().reverse()], 1e-6);
  expect(m2.length).toBe(1);
  expect(m2[0].length).toBe(5);
  // Distant paths stay apart; order of unrelated paths is kept.
  expect(mergePaths([left, [P(5, 5), P(6, 6)]], 1e-6).length).toBe(2);
  expect(mergePaths([left], 1e-6)).toEqual([left]);
  // Three-way chain.
  expect(mergePaths([left, [P(2, 4), P(3, 5)], right], 1e-6).length).toBe(1);
});

const row = (segments: ReturnType<typeof P>[][]): SceneRow => ({ id: "a", graph: { segments, contours: [], styled_contours: [], connected_paths: [], points: [], polygons: [], inequality_mesh: [] } } as unknown as SceneRow);

test("clipped tiles compose into one continuous stroke", () => {
  // y = x sampled separately on two abutting tiles.
  const a = { x_min: 0, x_max: 1, y_min: -5, y_max: 5 }, b = { x_min: 1, x_max: 2, y_min: -5, y_max: 5 };
  const ra = clipRows([row([[P(-1, -1), P(0.4, 0.4), P(1.3, 1.3)]])], a);
  const rb = clipRows([row([[P(0.7, 0.7), P(1.6, 1.6), P(2.5, 2.5)]])], b);
  const out = composeRows([ra, rb], 1e-6).get("a")!.graph!;
  expect(out.segments.length).toBe(1);
  const xs = out.segments[0].map(p => p.x);
  expect(xs[0]).toBeCloseTo(0); expect(xs.at(-1)).toBeCloseTo(2);
  expect(new Set(xs).size).toBe(xs.length);
});

test("a composed shader row does not keep one tile's scissor rectangles", () => {
  const row = { id: "s", error: null, value: null, missing: [], graph: { implicit_shader: {}, shader_tiles: [[0, 1, 0, 1]] } } as unknown as SceneRow;
  expect(composeRows([[row], [row]], 1e-6).get("s")!.graph!.shader_tiles).toBeUndefined();
});
