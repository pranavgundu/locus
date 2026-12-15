import type { SceneRow } from "../lib/types";
import { triangleCount } from "./surface-mesh";
import { lengthOf } from "./backend/point-buffer";

/** LRU bounded by geometry, not just entry count: a dense plot cannot fill RAM. */
export class SceneCache<T extends { rows: Map<string, SceneRow> }> {
  private entries = new Map<string, { value: T; weight: number }>();
  private weight = 0;
  constructor(private readonly maxVertices = 500_000, private readonly maxEntries = 8) {}
  get(key: string): T | undefined {
    const entry = this.entries.get(key);
    if (!entry) return;
    this.entries.delete(key);
    this.entries.set(key, entry);
    return entry.value;
  }
  set(key: string, value: T) {
    const old = this.entries.get(key);
    if (old) { this.weight -= old.weight; this.entries.delete(key); }
    let weight = 0;
    for (const row of value.rows.values()) {
      const g = row.graph;
      if (!g) continue;
      for (const key of ["segments", "contours", "space_segments"] as const) {
        const paths = (g[key] ?? []) as unknown[];
        for (let i = 0; i < paths.length; i++) weight += lengthOf(paths, i);
      }
      for (const c of g.styled_contours) weight += lengthOf(c, "points");
      for (const c of g.connected_paths) weight += lengthOf(c, "points");
      for (const c of g.polygons) weight += lengthOf(c, "vertices");
      for (const c of g.connected_paths3d ?? []) weight += lengthOf(c, "points");
      weight += lengthOf(g, "points") + lengthOf(g, "points3d") + 3 * (lengthOf(g, "inequality_mesh") + lengthOf(g, "polygon_mesh") + triangleCount(g.surface_mesh)) + 2 * lengthOf(g, "field_segments");
    }
    if (weight > this.maxVertices) return;
    this.entries.set(key, { value, weight }); this.weight += weight;
    while (this.weight > this.maxVertices || this.entries.size > this.maxEntries) {
      const first = this.entries.keys().next().value!;
      this.weight -= this.entries.get(first)!.weight;
      this.entries.delete(first);
    }
  }
}
