import type { SceneRow } from "../lib/types";
import { triangleCount } from "./surface-mesh";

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
      for (const paths of [g.segments, g.contours, g.space_segments ?? []]) for (const path of paths) weight += path.length;
      for (const c of g.styled_contours) weight += c.points.length;
      for (const c of g.connected_paths) weight += c.points.length;
      for (const c of g.polygons) weight += c.vertices.length;
      for (const c of g.connected_paths3d ?? []) weight += c.points.length;
      weight += g.points.length + (g.points3d?.length ?? 0) + 3 * (g.inequality_mesh.length + g.polygon_mesh.length + triangleCount(g.surface_mesh)) + 2 * (g.field_segments?.length ?? 0);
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
