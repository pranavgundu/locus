import type { GraphOutput, Pt, SceneRow } from "../lib/types";
import type { Bounds } from "./viewport";
import { clipGraph, mergeMeshes } from "./refinement";

/** World-aligned tiles at half-octave zoom levels, used for interim frames while panning.
 * A tile (level, i, j) covers [i*T, (i+1)*T] x [j*T, (j+1)*T] with T = 2^(level/2), so the
 * same tile is reusable at any pan offset. The exact padded-view pass still settles the picture. */
export type TileId = { level: number; i: number; j: number };

/** Interim tiling is off unless this is true or the page URL carries `?tiles`. */
export const PAN_TILES = false;
export const panTilesEnabled = () =>
  PAN_TILES || (typeof location !== "undefined" && /[?&]tiles\b/.test(location.search));

/** Most tiles one interim frame may need; beyond it the exact path is used. */
export const MAX_TILES = 64;
/** Extra ring of tiles beyond the padded view, so continued panning finds tiles already sampled. */
export const PREFETCH_RING = 1;
/** How far (in levels) the span must move past a level's centre before the level changes. */
export const LEVEL_HYSTERESIS = 0.15;

export const tileSize = (level: number) => 2 ** (level / 2);
export const tileKey = (t: TileId) => `${t.level},${t.i},${t.j}`;

/** Half-octave zoom level for a view span. Passing the previous level makes the
 * boundary sticky so a span hovering at a boundary does not flip between levels. */
export function levelFor(span: number, previous?: number): number {
  const exact = 2 * Math.log2(span);
  if (previous !== undefined && Math.abs(exact - previous) < 0.5 + LEVEL_HYSTERESIS) return previous;
  return Math.round(exact);
}

export const tileBounds = (t: TileId): Bounds => {
  const s = tileSize(t.level);
  return { x_min: t.i * s, x_max: (t.i + 1) * s, y_min: t.j * s, y_max: (t.j + 1) * s };
};

/** Tiles covering `b` plus `ring` extra tiles on every side, or null when more than `cap` are needed. */
export function coverTiles(b: Bounds, level: number, ring = PREFETCH_RING, cap = MAX_TILES): TileId[] | null {
  const s = tileSize(level);
  if (![b.x_min, b.x_max, b.y_min, b.y_max].every(Number.isFinite) || !(b.x_max > b.x_min) || !(b.y_max > b.y_min)) return null;
  const i0 = Math.floor(b.x_min / s) - ring, i1 = Math.ceil(b.x_max / s) - 1 + ring;
  const j0 = Math.floor(b.y_min / s) - ring, j1 = Math.ceil(b.y_max / s) - 1 + ring;
  if ((i1 - i0 + 1) * (j1 - j0 + 1) > cap) return null;
  const out: TileId[] = [];
  for (let j = j0; j <= j1; j++) for (let i = i0; i <= i1; i++) out.push({ level, i, j });
  return out;
}

/** Bounding box of a set of tiles. */
export function unionBounds(tiles: TileId[]): Bounds {
  const bs = tiles.map(tileBounds);
  return { x_min: Math.min(...bs.map(b => b.x_min)), x_max: Math.max(...bs.map(b => b.x_max)),
    y_min: Math.min(...bs.map(b => b.y_min)), y_max: Math.max(...bs.map(b => b.y_max)) };
}

/** Request order: nearest to the point just ahead of the view centre in the pan direction first. */
export function orderTiles(tiles: TileId[], centre: { x: number; y: number }, direction: { x: number; y: number }, span: number): TileId[] {
  const n = Math.hypot(direction.x, direction.y) || 1;
  const ax = centre.x + (direction.x / n) * span * 0.5, ay = centre.y + (direction.y / n) * span * 0.5;
  const score = (t: TileId) => { const s = tileSize(t.level); return Math.hypot((t.i + 0.5) * s - ax, (t.j + 0.5) * s - ay); };
  return tiles.map(t => ({ t, d: score(t) })).sort((a, b) => a.d - b.d || a.t.j - b.t.j || a.t.i - b.t.i).map(e => e.t);
}

/** Samples per tile at the quantised density: a tile spans T of a padded span of 1.5 T, so
 * it takes S/1.5 of the whole-window sample count whatever the exact zoom. */
export const tileSamples = (windowSamples: number) => Math.max(64, Math.ceil(windowSamples / 1.5));

/** Joins polylines whose endpoints coincide within `eps` (seams between tiles), dropping the duplicated point. */
export function mergePaths(paths: Pt[][], eps: number): Pt[][] {
  if (paths.length < 2 || !(eps > 0)) return paths;
  const cell = (v: number) => Math.round(v / eps);
  const ends = new Map<string, number[]>();
  const add = (p: Pt, idx: number) => { const k = cell(p.x) + "," + cell(p.y); (ends.get(k) ?? ends.set(k, []).get(k)!).push(idx); };
  paths.forEach((p, idx) => { if (p.length) { add(p[0], idx); add(p[p.length - 1], idx); } });
  const used = new Set<number>();
  const near = (p: Pt, self: number): number => {
    const cx = cell(p.x), cy = cell(p.y);
    for (let dx = -1; dx <= 1; dx++) for (let dy = -1; dy <= 1; dy++) for (const idx of ends.get((cx + dx) + "," + (cy + dy)) ?? []) {
      if (idx === self || used.has(idx)) continue;
      const q = paths[idx];
      if (Math.hypot(q[0].x - p.x, q[0].y - p.y) <= eps || Math.hypot(q[q.length - 1].x - p.x, q[q.length - 1].y - p.y) <= eps) return idx;
    }
    return -1;
  };
  const out: Pt[][] = [];
  paths.forEach((first, self) => {
    if (used.has(self) || !first.length) return;
    used.add(self);
    let chain = first.slice();
    for (const tail of [true, false]) {
      for (let guard = 0; guard < paths.length; guard++) {
        const at = tail ? chain[chain.length - 1] : chain[0];
        const idx = near(at, -1);
        if (idx < 0) break;
        const q = paths[idx];
        used.add(idx);
        const qStart = Math.hypot(q[0].x - at.x, q[0].y - at.y) <= eps;
        // Tail: continue away from the joint. Head: prepend a piece that ends at the joint.
        chain = tail ? chain.concat(qStart ? q.slice(1) : q.slice(0, -1).reverse())
          : (qStart ? q.slice(1).reverse() : q.slice(0, -1)).concat(chain);
      }
    }
    out.push(chain);
  });
  return out;
}

/** Clips one sampled scene to its tile, so tiles abut exactly and share no geometry. */
export function clipRows(rows: SceneRow[], b: Bounds): SceneRow[] {
  return rows.map(r => r.graph && !r.graph.implicit_shader && !r.graph.periodic_lines?.length ? { ...r, graph: clipGraph(r.graph, b) } : r);
}

/** Concatenates per-tile clipped scenes (in `tiles` order) into one; strokes meeting at seams are merged.
 * Fields that are not viewport-local (points, labels, regressions) come from the first tile. Dash phase restarts at each unmerged polyline. */
export function composeRows(perTile: SceneRow[][], eps: number): Map<string, SceneRow> {
  const out = new Map<string, SceneRow>();
  if (!perTile.length) return out;
  for (const row of perTile[0]) {
    const g = row.graph;
    // A tile's shader rectangles say nothing about the other tiles, and the composed bounds cover them all.
    if (g?.implicit_shader) { out.set(row.id, { ...row, graph: { ...g, shader_tiles: undefined } }); continue; }
    if (!g || g.periodic_lines?.length) { out.set(row.id, row); continue; }
    const parts = perTile.map(rows => rows.find(r => r.id === row.id)?.graph).filter((x): x is GraphOutput => !!x);
    out.set(row.id, { ...row, graph: { ...g,
      segments: mergePaths(parts.flatMap(p => p.segments), eps), contours: mergePaths(parts.flatMap(p => p.contours), eps),
      styled_contours: parts.flatMap(p => p.styled_contours), ...mergeMeshes(parts),
      quality: parts.some(p => p.quality === "partial") ? "partial" : g.quality } });
  }
  return out;
}

/** Bounded LRU of sampled, clipped tiles. */
export class TileRows {
  private map = new Map<string, SceneRow[]>();
  constructor(private readonly limit = 256) {}
  get(key: string) { const v = this.map.get(key); if (v) { this.map.delete(key); this.map.set(key, v); } return v; }
  set(key: string, rows: SceneRow[]) {
    this.map.delete(key); this.map.set(key, rows);
    while (this.map.size > this.limit) this.map.delete(this.map.keys().next().value!);
  }
  clear() { this.map.clear(); }
}
