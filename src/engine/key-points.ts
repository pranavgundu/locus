import { importantPoints, type GraphPoint } from "../lib/graph-points";
import type { GraphOutput, Item, SceneRow } from "../lib/types";
import type { Bounds } from "./viewport";
import type { KeyPointQuery } from "./scene";

const KINDS: Partial<Record<GraphPoint["kind"], KeyPointQuery["kind"]>> = {
  "x-intercept": "root", "y-intercept": "y_intercept", minimum: "minimum", maximum: "maximum", intersection: "intersection",
  leftmost: "leftmost", rightmost: "rightmost",
};
const MAX_POINTS = 250;
/** Main-thread time spent finding intersections between yields: half a 60 Hz
 * frame, so input and drawing still get the rest of the frame. */
const SLICE_MS = 8;
const labelPriority = (p: GraphPoint) => p.kind === "intersection" ? 2 : p.kind.endsWith("intercept") ? 1 : 0;

/** Refine features independently of scene redraws. Implicit candidates stay
 * hidden until confirmed; other curves can use a sampled preview. Yield
 * between slices of curve pairs so intersections cannot hold up the dots. */
export async function resolveKeyPoints(args: {
  graphs: Map<string, GraphOutput>; mine: string[]; others: string[]; bounds: Bounds;
  sample: () => Promise<(SceneRow & { featureKind?: string })[]>;
  refine: (queries: KeyPointQuery[]) => Promise<({ x: number; y: number } | null)[] | null>;
  publish: (points: GraphPoint[]) => void; cancelled: () => boolean; yield: () => Promise<void>;
}) {
  const { mine, bounds, cancelled } = args;
  const graphs = new Map(args.graphs);
  const strict = new Set([...graphs].filter(([, g]) => g.implicit_shader || g.contours.length || g.styled_contours.length).map(([id]) => id));
  const confirmed = new WeakSet<GraphPoint>();
  const subset = (ids: string[]) => new Map(ids.flatMap(id => graphs.has(id) ? [[id, graphs.get(id)!] as const] : []));
  const items = (ids: string[]) => ids.map(id => ({ id, kind: "expression", hidden: false }) as Item);
  const own = () => importantPoints(subset(mine), items(mine), bounds).points.slice(0, MAX_POINTS);
  // Implicit candidates stay hidden until confirmed, so a run's first previews
  // can be empty. Publishing that would wipe the confirmed points of the run it
  // replaces (a settled view, a refined document) until confirmation arrives,
  // and a hover landing in that gap gets no feature label. Hold empty lists back
  // until the run has something to show, or has finished with nothing.
  let shown = false;
  const publish = (points: GraphPoint[], final = false) => {
    if (cancelled()) return;
    const unique: GraphPoint[] = [];
    for (const p of points) {
      if (p.ids.some(id => strict.has(id)) && !confirmed.has(p)) continue;
      const duplicate = unique.findIndex(q => (q.kind === p.kind || (confirmed.has(q) && confirmed.has(p))) && q.ids.join() === p.ids.join() &&
        Math.hypot(q.x - p.x, q.y - p.y) <= Number.EPSILON * 256 * Math.max(Math.abs(p.x), Math.abs(p.y), Math.abs(q.x), Math.abs(q.y), 1e-12));
      if (duplicate < 0) unique.push(p);
      else if (labelPriority(p) > labelPriority(unique[duplicate])) unique[duplicate] = p;
    }
    if (!unique.length && !shown && !final) return;
    shown = true;
    args.publish(unique);
  };
  const refine = async (points: GraphPoint[]) => {
    const queries = points.flatMap((p, index) => KINDS[p.kind] ? [{ index, query: {
      kind: KINDS[p.kind]!, graph: p.ids[0], other: p.ids[1], x: p.x, y: p.y,
      window: Math.max(p.windowX ?? 0, (bounds.x_max - bounds.x_min) / 1600, Number.EPSILON * Math.max(1, Math.abs(p.x)) * 64),
      window_y: Math.max(p.windowY ?? 0,(bounds.y_max-bounds.y_min)/1600,Number.EPSILON*Math.max(1,Math.abs(p.y))*64),
    } }] : []);
    if (!queries.length || cancelled()) return points;
    const exact = await args.refine(queries.map(q => q.query)).catch(() => null);
    if (!exact || cancelled()) return points;
    const next = [...points];
    exact.forEach((p, i) => {
      if (p && Number.isFinite(p.x) && Number.isFinite(p.y) && p.x >= bounds.x_min && p.x <= bounds.x_max && p.y >= bounds.y_min && p.y <= bounds.y_max) {
        next[queries[i].index] = { ...next[queries[i].index], ...p };
        confirmed.add(next[queries[i].index]);
      }
    });
    return next;
  };

  const preview = own();
  publish(preview);
  const previewRefinement = refine(preview);
  const sampling = args.sample().catch(() => []);
  let points = await previewRefinement;
  publish(points);
  const rows = await sampling;
  if (cancelled()) return;
  for (const row of rows) if (row.graph) {
    graphs.set(row.id, row.graph);
    if (row.featureKind === "implicit") strict.add(row.id);
  }
  if (rows.some(row => row.graph)) {
    points = own();
    points = await refine(points);
    publish(points);
  }
  // Nothing to hold back for any longer: an empty result is the answer.
  if (!shown) publish(points, true);
  // Find crossings for as many curve pairs as fit in one slice of main-thread
  // time, then confirm them in one engine request: one round trip and one
  // redraw per slice instead of per pair, which with many curves stretched a
  // few milliseconds of work across a frame per curve.
  const others = args.others.slice(0, 48);
  for (let next = 0; next < others.length;) {
    if (points.length >= MAX_POINTS || cancelled()) break;
    await args.yield();
    if (cancelled()) return;
    const crossings: GraphPoint[] = [], start = performance.now();
    do {
      const other = others[next++], ids = [...mine, other];
      crossings.push(...importantPoints(subset(ids), items(ids), bounds).points
        .filter(p => p.kind === "intersection" && p.ids.includes(other)).slice(0, MAX_POINTS - points.length - crossings.length));
    } while (next < others.length && points.length + crossings.length < MAX_POINTS && performance.now() - start < SLICE_MS);
    if (!crossings.length) continue;
    publish([...points, ...crossings]);
    const refined = await refine(crossings);
    if (cancelled()) return;
    points = [...points, ...refined];
    publish(points);
  }
}
