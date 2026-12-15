import type { GraphOutput, SceneRow } from "../../lib/types";
import type { PreparedScene } from "./protocol";
import { lengthOf } from "./point-buffer";

/** Geometry kept per row, for rows whose inputs have not changed between plans. */
type Entry = { fingerprint: string; graph: GraphOutput | null; error?: { value: string | null } };
type Configuration = { key: string; rows: Map<string, Entry>; weight: number };

/** Sampling configurations (viewport and options) kept at once: a slider drag alternates preview and full density. */
const CONFIGURATIONS = 3;
/** Rough vertex budget over all configurations, so dense plots cannot fill memory. */
const MAX_WEIGHT = 1_500_000;

/** Counts without reading lazy point arrays, which would build every result on the main thread. */
function weight(g: GraphOutput | null): number {
  if (!g) return 1;
  let n = 16 + lengthOf(g, "points") + 3 * (lengthOf(g, "inequality_mesh") + lengthOf(g, "polygon_mesh"));
  for (const key of ["segments", "contours", "space_segments"] as const) {
    const paths = (g[key] ?? []) as unknown[];
    for (let i = 0; i < paths.length; i++) n += lengthOf(paths, i);
  }
  for (const c of g.styled_contours) n += lengthOf(c, "points");
  for (const c of g.connected_paths) n += lengthOf(c, "points");
  for (const c of g.polygons) n += lengthOf(c, "vertices");
  for (const c of g.connected_paths3d ?? []) n += lengthOf(c, "points");
  n += lengthOf(g, "points3d") + 2 * lengthOf(g, "field_segments");
  // Meshes may be packed typed arrays; count them by their length.
  const mesh = g.surface_mesh as unknown as { positions?: { length: number } } | null | undefined;
  n += mesh?.positions?.length ?? 0;
  return n;
}

/**
 * Per-row geometry, keyed by the engine's fingerprint of each row (its graph plus
 * everything it reads), and by the viewport and sampling options. A row is reused
 * only when all three match, so what it returns is what resampling would; a row
 * without a fingerprint, or one whose id is shared by several graphs, is never
 * cached. Reused rows hand back the identical `GraphOutput`, so a renderer can tell
 * that the geometry did not change.
 */
export class RowGeometryCache {
  private configurations: Configuration[] = [];

  /** The rows of `plan` that need sampling, and the finished rows that do not. */
  split(plan: PreparedScene, configuration: string): { reused: Map<string, SceneRow>; dirty: string[] } {
    const reused = new Map<string, SceneRow>();
    const dirty: string[] = [];
    const entries = this.configurations.find((c) => c.key === configuration)?.rows;
    if (entries) this.touch(configuration);
    const rows = new Map(plan.rows.map((row) => [row.id, row] as const));
    const counts = new Map<string, number>();
    for (const g of plan.graphs) counts.set(g.id, (counts.get(g.id) ?? 0) + 1);
    for (const { id } of plan.graphs) {
      const entry = entries?.get(id);
      const row = rows.get(id);
      const print = plan.fingerprints?.[id];
      if (entry && row && print !== undefined && counts.get(id) === 1 && entry.fingerprint === print)
        reused.set(id, { ...row, graph: entry.graph, error: entry.error ? entry.error.value : row.error });
      else dirty.push(id);
    }
    return { reused, dirty };
  }

  /** Remembers freshly sampled rows of `plan`. */
  store(plan: PreparedScene, configuration: string, sampled: Iterable<SceneRow>) {
    let config = this.configurations.find((c) => c.key === configuration);
    if (!config) {
      config = { key: configuration, rows: new Map(), weight: 0 };
      this.configurations.push(config);
    }
    this.touch(configuration);
    const live = new Set(plan.graphs.map((g) => g.id));
    const rows = new Map(plan.rows.map((row) => [row.id, row] as const));
    const counts = new Map<string, number>();
    for (const g of plan.graphs) counts.set(g.id, (counts.get(g.id) ?? 0) + 1);
    for (const id of config.rows.keys()) if (!live.has(id)) config.rows.delete(id);
    for (const row of sampled) {
      const print = plan.fingerprints?.[row.id];
      const before = rows.get(row.id);
      if (print === undefined || !before || counts.get(row.id) !== 1) {
        config.rows.delete(row.id);
        continue;
      }
      config.rows.set(row.id, {
        fingerprint: print,
        graph: row.graph,
        ...(row.error !== before.error ? { error: { value: row.error } } : {}),
      });
    }
    config.weight = 0;
    for (const entry of config.rows.values()) config.weight += weight(entry.graph);
    this.evict();
  }

  clear() {
    this.configurations = [];
  }

  private touch(configuration: string) {
    const at = this.configurations.findIndex((c) => c.key === configuration);
    if (at >= 0 && at < this.configurations.length - 1) this.configurations.push(...this.configurations.splice(at, 1));
  }

  private evict() {
    // Least recently used first; the newest configuration always stays.
    while (this.configurations.length > 1 &&
      (this.configurations.length > CONFIGURATIONS || this.configurations.reduce((n, c) => n + c.weight, 0) > MAX_WEIGHT))
      this.configurations.shift();
    const newest = this.configurations[0];
    if (this.configurations.length === 1 && newest.weight > MAX_WEIGHT) this.configurations = [];
  }
}
