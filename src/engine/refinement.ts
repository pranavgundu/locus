import type { GraphOutput, Pt, SceneRow, Triangle, VertexColor } from "../lib/types";
import type { Bounds } from "./viewport";
import { mixColor } from "./colors";
import { refinementConcurrency, workerLimit } from "./backend/scheduling";
import { measure } from "./backend/buffers";

function splitBounds(b: Bounds): Bounds[] {
  const x = b.x_min + (b.x_max - b.x_min) / 2, y = b.y_min + (b.y_max - b.y_min) / 2;
  return [
    { ...b, x_max: x, y_max: y }, { ...b, x_min: x, y_max: y },
    { ...b, x_max: x, y_min: y }, { ...b, x_min: x, y_min: y },
  ];
}

/** A function of x is sampled along x alone, so its tiles are four side-by-side strips of full height. */
function splitStrips(b: Bounds): Bounds[] {
  const at = (k: number) => k === 4 ? b.x_max : b.x_min + (b.x_max - b.x_min) * k / 4;
  return [0, 1, 2, 3].map(k => ({ ...b, x_min: at(k), x_max: at(k + 1) }));
}

/** A function strip this narrow (device px) is not split again: one sample already spends hundreds of
 * evaluations on every pixel column, so what is still unresolved cannot be seen. */
const STRIP_MIN_PX = 16;
/** Most tiles one parametric or polar row may ask for. Each samples the whole parameter range, and a
 * curve that is unresolved everywhere would otherwise be divided down to single pixels. */
const CURVE_TILE_LIMIT = 512;

/** Whether the strokes already cover a strip: in every pixel column the curve travels its own local height
 * more than once, so its turns are closer than the width of a line and more samples cannot change the picture.
 * Returns one path up and down every column that paints the same area, or null where the strip is not full. */
export function filledStrip(paths: Pt[][], b: Bounds, width: number, height: number): Pt[] | null {
  const n = Math.max(1, Math.ceil(width)), sx = n / (b.x_max - b.x_min), sy = height / (b.y_max - b.y_min);
  const ink = new Float64Array(n), low = new Float64Array(n).fill(Infinity), high = new Float64Array(n).fill(-Infinity);
  for (const path of paths) for (let i = 1; i < path.length; i++) {
    const swap = path[i].x < path[i - 1].x, a = path[swap ? i : i - 1], c = path[swap ? i - 1 : i];
    const x0 = (a.x - b.x_min) * sx, x1 = (c.x - b.x_min) * sx, y0 = a.y * sy, y1 = c.y * sy;
    if (!Number.isFinite(x0 + x1 + y0 + y1)) continue;
    const first = Math.max(0, Math.min(n - 1, Math.floor(x0))), last = Math.max(first, Math.min(n - 1, Math.ceil(x1) - 1));
    for (let k = first; k <= last; k++) {
      const at = (x: number) => x1 > x0 ? y0 + (y1 - y0) * Math.max(0, Math.min(1, (x - x0) / (x1 - x0))) : x === k ? y0 : y1;
      const from = at(k), to = at(k + 1);
      ink[k] += Math.abs(to - from);
      low[k] = Math.min(low[k], from, to); high[k] = Math.max(high[k], from, to);
    }
  }
  if (!ink.every((v, k) => high[k] > low[k] && v >= 2 * (high[k] - low[k]))) return null;
  return Array.from(ink).flatMap((_, k) => [{ x: b.x_min + (k + 0.25) / sx, y: low[k] / sy }, { x: b.x_min + (k + 0.75) / sx, y: high[k] / sy }]);
}

/** Clip strokes at tile edges so replacing a tile cannot leave coarse strokes behind. */
export function clipPaths(paths: Pt[][], b: Bounds): Pt[][] {
  const out: Pt[][] = [];
  for (const path of paths) {
    let current: Pt[] = [];
    for (let i = 1; i < path.length; i++) {
      const a = path[i - 1], c = path[i], dx = c.x - a.x, dy = c.y - a.y;
      // Liang-Barsky against the four edges, unrolled: this runs once per sample
      // point on every geometry upload, so it must not allocate.
      let lo = 0, hi = 1, valid = true, p: number, q: number;
      p = -dx; q = a.x - b.x_min;
      if (p === 0) { if (q < 0) valid = false; } else if (p < 0) lo = Math.max(lo, q / p); else hi = Math.min(hi, q / p);
      p = dx; q = b.x_max - a.x;
      if (p === 0) { if (q < 0) valid = false; } else if (p < 0) lo = Math.max(lo, q / p); else hi = Math.min(hi, q / p);
      p = -dy; q = a.y - b.y_min;
      if (p === 0) { if (q < 0) valid = false; } else if (p < 0) lo = Math.max(lo, q / p); else hi = Math.min(hi, q / p);
      p = dy; q = b.y_max - a.y;
      if (p === 0) { if (q < 0) valid = false; } else if (p < 0) lo = Math.max(lo, q / p); else hi = Math.min(hi, q / p);
      if (!valid || lo > hi) { current = []; continue; }
      const start: Pt = { x: a.x + lo * dx, y: a.y + lo * dy }, end: Pt = { x: a.x + hi * dx, y: a.y + hi * dy };
      // A clipped end lies on the stroke, so it takes the blend of its neighbours' colors.
      const shade = (t: number) => a.c && c.c ? mixColor(a.c, c.c, t) : a.c ?? c.c;
      const sa = shade(lo), sb = shade(hi);
      if (sa) start.c = sa;
      if (sb) end.c = sb;
      const last = current.at(-1);
      if (!last || last.x !== start.x || last.y !== start.y) { current = [start]; out.push(current); }
      current.push(end);
    }
  }
  return out;
}

type Mesh = Pick<GraphOutput, "inequality_mesh" | "inequality_mesh_colors">;
const noColor: VertexColor = [-1, 0, 0];

export function mergeMeshes(parts: Mesh[]): Mesh {
  return {
    inequality_mesh: parts.flatMap(p => p.inequality_mesh),
    inequality_mesh_colors: parts.some(p => p.inequality_mesh_colors?.length)
      ? parts.flatMap(p => p.inequality_mesh_colors?.length === p.inequality_mesh.length
        ? p.inequality_mesh_colors : p.inequality_mesh.map((_, i) => p.inequality_mesh_colors?.[i] ?? noColor))
      : undefined,
  };
}

function clipMesh({ inequality_mesh: mesh, inequality_mesh_colors: colors }: Mesh, b: Bounds): Mesh {
  const clipped = colors?.length ? [] as VertexColor[] : undefined;
  const result: Triangle[] = [];
  for (const [index, triangle] of mesh.entries()) {
    let polygon: Pt[] = triangle;
    for (const [axis, edge, sign] of [["x", b.x_min, 1], ["x", b.x_max, -1], ["y", b.y_min, 1], ["y", b.y_max, -1]] as const) {
      const next: Pt[] = [];
      for (let i = 0; i < polygon.length; i++) {
        const a = polygon[i], c = polygon[(i + 1) % polygon.length];
        const insideA = (a[axis] - edge) * sign >= 0, insideC = (c[axis] - edge) * sign >= 0;
        if (insideA) next.push(a);
        if (insideA !== insideC) {
          const t = (edge - a[axis]) / (c[axis] - a[axis]);
          next.push({ x: a.x + t * (c.x - a.x), y: a.y + t * (c.y - a.y) });
        }
      }
      polygon = next;
    }
    for (let i = 1; i + 1 < polygon.length; i++) {
      result.push([polygon[0], polygon[i], polygon[i + 1]]);
      clipped?.push(colors?.[index] ?? noColor);
    }
  }
  return { inequality_mesh: result, inequality_mesh_colors: clipped };
}

export function clipGraph(g: GraphOutput, b: Bounds): GraphOutput {
  const t = performance.now();
  const out = clipGraphUntimed(g, b);
  measure("locus:clipGraph", t, 0, 0);
  return out;
}

function clipGraphUntimed(g: GraphOutput, b: Bounds): GraphOutput {
  return { ...g, segments: clipPaths(g.segments, b), contours: clipPaths(g.contours, b),
    styled_contours: g.styled_contours.flatMap(c => clipPaths([c.points], b).map(points => ({ ...c, points }))),
    ...clipMesh(g, b) };
}

type PlanKind = { type: string; items?: PlanKind[] };
type Prepared = { rows: SceneRow[]; graphs: { id: string; kind: PlanKind; visible?: boolean }[]; context: unknown;
  /** Per graph id, a digest of everything its geometry depends on besides viewport and options. */
  fingerprints?: Record<string, string> };

/** A list row (`y²/2 − cos x = [a, b, c]`) is a group of graphs; it is judged by its members. */
const memberKinds = (kind: PlanKind): string[] =>
  kind.type === "group" && Array.isArray(kind.items) ? kind.items.flatMap(memberKinds) : [kind.type];
/** Contour families are refined even when complete: their first pass is a coarse lattice. */
const CONTOURED = /^(implicit|inequality|region|polar_implicit|polar_inequality)$/;
/** Only viewport-local 2D geometry can be tiled (3D and integral families cannot). */
const tileable = (type: string) => /^(implicit|inequality|region|function|parametric|polar)/.test(type) && !/3d|surface/i.test(type);
/** Exact strokes, analytic line families and GPU curves need no contour tiles. */
export function needsRefinement(graph: GraphOutput): boolean {
  return !graph.implicit_shader && !graph.periodic_lines?.length
    && (graph.quality === "partial" || !graph.segments.length || graph.contours.length > 0
      || graph.styled_contours.length > 0 || graph.inequality_mesh.length > 0);
}

/** A quadtree node. Leaves carry a tile's clipped geometry; inner nodes memoise the
 * concatenation of their children so a finished tile only re-merges its own path. */
type Node = {
  bounds: Bounds; parent: Node | null; graph?: GraphOutput; kids?: Node[];
  merged?: { segments: Pt[][]; contours: Pt[][]; styled: GraphOutput["styled_contours"]; mesh: Mesh; partial: boolean };
};

function nodeMerge(n: Node): NonNullable<Node["merged"]> {
  if (n.merged) return n.merged;
  const t = performance.now();
  const out = nodeMergeUntimed(n);
  measure("locus:nodeMerge", t, 0, 0);
  return out;
}

function nodeMergeUntimed(n: Node): NonNullable<Node["merged"]> {
  if (!n.kids) {
    const g = n.graph!;
    return n.merged = { segments: g.segments, contours: g.contours, styled: g.styled_contours, mesh: g, partial: g.quality === "partial" };
  }
  const parts = n.kids.map(k => k.merged ?? nodeMergeUntimed(k));
  return n.merged = {
    segments: ([] as Pt[][]).concat(...parts.map(p => p.segments)),
    contours: ([] as Pt[][]).concat(...parts.map(p => p.contours)),
    styled: ([] as GraphOutput["styled_contours"]).concat(...parts.map(p => p.styled)),
    mesh: mergeMeshes(parts.map(p => p.mesh)),
    partial: parts.some(p => p.partial),
  };
}

function invalidate(n: Node | null) { for (; n && n.merged; n = n.parent) n.merged = undefined; }

/** Finished tiles per prepared document. `prepared` is the identity of the document and
 * its dependencies; the caller's `cacheKey` must cover every other sampling input. */
const TILE_CACHE_LIMIT = 20000; // bounds memory: roughly a few documents' worth of settled tiles

/** A least-recently-used store of finished tiles. A caller that owns one and passes it as
 * `store` keeps tiles across plans and generations; see `refineScene`'s `cacheKey`. */
export class TileStore {
  private tiles = new Map<string, { tile: GraphOutput; cost: number }>();
  private total = 0;
  private ids = new Set<string>();
  constructor(private readonly limit = TILE_CACHE_LIMIT, private readonly budget = TILE_POINT_BUDGET) {}
  get(key: string) {
    const entry = this.tiles.get(key);
    if (entry) { this.tiles.delete(key); this.tiles.set(key, entry); }
    return entry?.tile;
  }
  set(key: string, tile: GraphOutput) {
    const old = this.tiles.get(key);
    if (old) { this.total -= old.cost; this.tiles.delete(key); }
    const cost = tileCost(tile);
    this.tiles.set(key, { tile, cost });
    this.total += cost;
    // Evict least recently used first, but never the tile just stored.
    while (this.tiles.size > 1 && (this.tiles.size > this.limit || this.total > this.budget)) {
      const [k, e] = this.tiles.entries().next().value!;
      this.tiles.delete(k); this.total -= e.cost;
    }
  }
  /** Reports the row ids of the document now being drawn. When they share under half their
   * members with the previous document (a load, not an edit) every tile is dropped. */
  noteDocument(ids: Iterable<string>) {
    const next = new Set(ids), shared = [...next].filter((id) => this.ids.has(id)).length;
    const changed = this.ids.size > 0 && shared * 2 < Math.max(this.ids.size, next.size);
    this.ids = next;
    if (changed) this.clear();
    return changed;
  }
  get size() { return this.tiles.size; }
  /** Estimated points held, the quantity the budget bounds. */
  get points() { return this.total; }
  clear() { this.tiles.clear(); this.total = 0; }
}
/** Points held across all tiles; about 24 bytes each once nested arrays are counted, so tens of MB. */
const TILE_POINT_BUDGET = 2_000_000;

/** Estimated size of a tile: elements of its array fields, counting one level of nesting. */
export function tileCost(tile: GraphOutput): number {
  let n = 1;
  for (const value of Object.values(tile as Record<string, unknown>)) {
    if (ArrayBuffer.isView(value)) n += (value as { length?: number }).length ?? 0;
    else if (Array.isArray(value)) for (const item of value) n += Array.isArray(item) || ArrayBuffer.isView(item) ? (item as ArrayLike<unknown>).length : 1;
  }
  return n;
}
const tileCaches = new WeakMap<object, TileStore>();

const boundsKey = (b: Bounds) => `${b.x_min},${b.x_max},${b.y_min},${b.y_max}`;

/** Each unfinished visible tile is subdivided; sampling runs on a bounded pool of jobs. */
export async function refineScene(args: {
  prepared: Prepared; rows: Map<string, SceneRow>; bounds: Bounds; visible: Bounds;
  width: number; height: number; cancelled: () => boolean;
  /** Samples only `ids` from the whole plan, so workers keep one installed document. */
  sample: (prepared: Prepared, bounds: Bounds, resolution: number, ids: string[]) => Promise<{ rows: SceneRow[] }>;
  publish: (rows: Map<string, SceneRow>) => void;
  /** Tile jobs in flight; defaults to the engine pool size (at least 4, one tile's children). */
  concurrency?: number;
  /** Identifies every sampling input besides the prepared document, tile bounds and
   * resolution (density, shader preference, ...). Finished tiles are reused across
   * generations only when it is given and equal; without it nothing is cached.
   * It must cover everything `sample` receives other than `prepared`, `ids`, the tile
   * bounds and the resolution: `samples`, `prefer_implicit_shader`, the CPU-only
   * implicit ids and any other option, the mode, and the window size and device pixel
   * ratio (width and height are also mixed in). Without `store`, tiles live as long as
   * the `prepared` object. */
  cacheKey?: string;
  /** A caller-owned store that outlives plan objects. Tiles are keyed by the row's
   * `prepared.fingerprints` entry (so an edit to any other row keeps them), `cacheKey`,
   * the window size, tile bounds and resolution. Tile content does not depend on the
   * visible bounds (they only choose which tiles are requested), so they are not in the
   * key; this lets a pan reuse the tiles it overlaps. A row without a fingerprint is
   * never stored. Requires `cacheKey`. */
  store?: TileStore;
}) {
  const { prepared, bounds, visible, cancelled, sample, publish } = args;
  const limit = Math.max(1, Math.floor(args.concurrency
    ?? refinementConcurrency(workerLimit(typeof navigator === "undefined" ? 1 : navigator.hardwareConcurrency || 1))));
  const intersects = (b: Bounds) => b.x_min < visible.x_max && b.x_max > visible.x_min && b.y_min < visible.y_max && b.y_max > visible.y_min;
  const pixelsOf = (b: Bounds) => Math.max((b.x_max - b.x_min) / (visible.x_max - visible.x_min) * args.width,
    (b.y_max - b.y_min) / (visible.y_max - visible.y_min) * args.height);
  const cache = args.cacheKey === undefined ? null
    : args.store ?? tileCaches.get(prepared) ?? tileCaches.set(prepared, new TileStore()).get(prepared)!;
  const rowTag = (id: string) => args.store ? prepared.fingerprints?.[id] : "";
  const prefix = `${args.cacheKey}|${args.width}x${args.height}|`;
  const rows = new Map(args.rows);

  /** `strips`: every member is a function of x. `allowance`: tiles the row may still request. */
  type Graph = { row: SceneRow; base: GraphOutput; root: Node; ids: string[]; strips: boolean; allowance: number };
  const split = (graph: Graph, b: Bounds) => graph.strips ? splitStrips(b) : splitBounds(b);
  /** Whether a partial tile should be divided again. A function's strip that its strokes fill is finished, and
   *  keeps only the outline of what it fills: thousands of strokes on one pixel column cost memory and frames. */
  const worthSplitting = (graph: Graph, kid: Node) => {
    if (graph.allowance <= 0) return false;
    if (!graph.strips) return pixelsOf(kid.bounds) > 1;
    const b = kid.bounds, g = kid.graph!, width = (b.x_max - b.x_min) / (visible.x_max - visible.x_min) * args.width;
    const filled = filledStrip(g.segments, b, width, (b.y_max - b.y_min) / (visible.y_max - visible.y_min) * args.height);
    if (filled && !g.segments.some(path => path.some(p => p.c))) kid.graph = { ...g, segments: [filled] };
    return !filled && width > STRIP_MIN_PX;
  };
  type Group = { graph: Graph; node: Node; slots: (GraphOutput | null)[]; waiting: number; failed: boolean };
  type Job = { group: Group; index: number; bounds: Bounds; resolution: number; key: string | null };
  const queue: Job[] = [];
  const dirty = new Set<Graph>();
  let inflight = 0, failure: unknown, hasFailure = false;

  const flush = () => {
    if (!dirty.size || cancelled()) { dirty.clear(); return; }
    for (const g of dirty) {
      const m = nodeMerge(g.root);
      rows.set(g.row.id, { ...g.row, graph: { ...g.base, quality: m.partial ? "partial" : "complete",
        segments: m.segments, contours: m.contours, styled_contours: m.styled, inequality_mesh: m.mesh.inequality_mesh, inequality_mesh_colors: m.mesh.inequality_mesh_colors } });
    }
    dirty.clear();
    publish(new Map(rows));
  };

  const enqueue = (graph: Graph, node: Node) => {
    const children = split(graph, node.bounds);
    const group: Group = { graph, node, slots: [null, null, null, null], waiting: 0, failed: false };
    const jobs: Job[] = [];
    children.forEach((b, index) => {
      if (!intersects(b)) { group.slots[index] = clipGraph(node.graph!, b); return; }
      const resolution = Math.max(8, Math.min(100, Math.ceil(pixelsOf(b))));
      group.waiting++;
      graph.allowance--;
      const tag = rowTag(graph.row.id);
      jobs.push({ group, index, bounds: b, resolution, key: tag === undefined ? null : `${tag}|${prefix}${graph.row.id}|${boundsKey(b)}|${resolution}` });
    });
    queue.push(...jobs);
  };

  /** A group lands whole, so a tile is never replaced while a sibling is pending. */
  const land = (job: Job, tile: GraphOutput | null) => {
    const group = job.group;
    if (tile) group.slots[job.index] = tile; else group.failed = true;
    if (--group.waiting > 0 || group.failed || cancelled()) return;
    const { graph, node } = group;
    node.kids = split(graph, node.bounds).map((b, i) => ({ bounds: b, parent: node, graph: group.slots[i]! }));
    node.graph = undefined;
    invalidate(node);
    node.merged = undefined;
    dirty.add(graph);
    for (const kid of node.kids) {
      const g = kid.graph!;
      if (g.quality === "partial" && intersects(kid.bounds) && worthSplitting(graph, kid)) enqueue(graph, kid);
    }
  };

  const graphs: Graph[] = [];
  const initial: Graph[][] = [[], [], [], []];
  for (const plan of prepared.graphs) {
    if (plan.visible === false) continue;
    const row = rows.get(plan.id), base = row?.graph;
    const kinds = memberKinds(plan.kind);
    if (!row || !base || !needsRefinement(base) || (!kinds.every(k => CONTOURED.test(k)) && base.quality !== "partial")) continue;
    if (!kinds.length || !kinds.every(tileable)) continue;
    const root: Node = { bounds, parent: null };
    const graph: Graph = { row, base, root, ids: [plan.id], strips: kinds.every(k => k === "function"),
      allowance: kinds.every(k => CONTOURED.test(k)) ? Infinity : CURVE_TILE_LIMIT };
    root.kids = split(graph, bounds).map(b => ({ bounds: b, parent: root, graph: clipGraph(base, b) }));
    graphs.push(graph);
    root.kids.forEach((kid, q) => { if (intersects(kid.bounds)) initial[q].push(graph); });
  }
  // Show one region of every row before polishing the rest of the first row.
  const roots = new Map(graphs.map(g => [g, g.root.kids!]));
  initial.forEach((list, q) => list.forEach(g => enqueue(g, roots.get(g)![q])));

  return new Promise<void>((resolve, reject) => {
    const pump = () => {
      while (!cancelled() && queue.length && inflight < limit) {
        const job = queue.shift()!;
        const hit = cache && job.key !== null ? cache.get(job.key) : undefined;
        if (hit) { land(job, hit); continue; }
        inflight++;
        const { group } = job;
        sample(prepared, job.bounds, job.resolution, group.graph.ids).then(output => {
          inflight--;
          if (cancelled()) return;
          const result = output.rows.find(r => r.id === group.graph.row.id);
          let tile: GraphOutput | null = null;
          if (result?.graph && !result.error) {
            tile = clipGraph(result.graph, job.bounds);
            if (cache && job.key !== null) cache.set(job.key, tile);
          }
          land(job, tile);
        }, error => {
          inflight--;
          if (!hasFailure) { hasFailure = true; failure = error; }
        }).finally(() => { flush(); pump(); });
      }
      flush();
      if (inflight === 0 && (cancelled() || !queue.length)) {
        if (hasFailure && !cancelled()) reject(failure); else resolve();
      }
    };
    pump();
  });
}
