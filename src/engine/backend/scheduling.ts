export function workerLimit(cores: number, memoryGiB?: number): number {
  const cpu = Number.isFinite(cores) ? Math.max(1, Math.floor(cores) - 1) : 1;
  const memory =
    memoryGiB && Number.isFinite(memoryGiB)
      ? Math.max(1, Math.floor(memoryGiB * 2))
      : 8;
  return Math.max(1, Math.min(32, cpu, memory));
}

const HEAVY_KIND = /implicit|inequality|region|surface/;
/** Static cost estimate of sampling one graph of this kind. */
export const graphWeight = (kind: string): number => (HEAVY_KIND.test(kind) ? 8 : 1);

export function sceneConcurrency(kinds: string[], limit: number): number {
  const weight = kinds.reduce((sum, kind) => sum + graphWeight(kind), 0);
  return Math.max(1, Math.min(limit, kinds.length, Math.ceil(weight / 8)));
}

/** Longest-processing-time-first assignment of items to `bins` workers. Returns
 * item indices per bin; ties break by lower index so the result is deterministic. */
export function lptAssign(weights: number[], bins: number): number[][] {
  const out = Array.from({ length: Math.max(1, bins) }, () => [] as number[]);
  const load = out.map(() => 0);
  const order = weights.map((_, i) => i).sort((a, b) => weights[b] - weights[a] || a - b);
  for (const i of order) {
    let best = 0;
    for (let b = 1; b < out.length; b++) if (load[b] < load[best]) best = b;
    out[best].push(i);
    load[best] += weights[i];
  }
  for (const bin of out) bin.sort((a, b) => a - b);
  return out;
}

/** Tile jobs refinement keeps in flight for a pool of `limit` workers: the pool size,
 * but at least one tile's four children. The pool is asked for the same capacity, so
 * the jobs refinement issues are never more than the workers that may exist for them. */
export const refinementConcurrency = (limit: number): number => Math.max(4, Math.floor(limit) || 1);

export type CostItem = { key: string; kind: string };

/** Moving average of measured sampling time per row. Measurements replace the static
 * per-kind weights; rows never measured are valued at the static weight times the
 * measured ms-per-static-unit of the rows that were, so both share one unit. */
export const MIN_MEASURED_MS = 0.05;
export class CostModel {
  private ms = new Map<string, number>();
  constructor(private readonly capacity = 4096, private readonly smoothing = 0.3) {}

  record(key: string, ms: number) {
    if (!Number.isFinite(ms) || ms < 0) return;
    ms = Math.max(MIN_MEASURED_MS, ms); // a timer-resolution 0 must not zero the whole scale
    const before = this.ms.get(key);
    this.ms.delete(key);
    this.ms.set(key, before === undefined ? ms : (1 - this.smoothing) * before + this.smoothing * ms);
    if (this.ms.size > this.capacity) this.ms.delete(this.ms.keys().next().value!);
  }

  /** Weights for `items`, and whether they are in milliseconds (any measurement existed). */
  weights(items: CostItem[]): { weights: number[]; measured: boolean } {
    const known = items.map((item) => this.ms.get(item.key));
    let ms = 0, units = 0;
    known.forEach((value, i) => { if (value !== undefined) { ms += value; units += graphWeight(items[i].kind); } });
    if (!units) return { weights: items.map((item) => graphWeight(item.kind)), measured: false };
    const scale = ms / units;
    return { weights: items.map((item, i) => Math.max(1e-3, known[i] ?? graphWeight(item.kind) * scale)), measured: true };
  }

  /** Charges a job's engine time to its rows in proportion to their current weights
   * (exactly, for a one-row job), so the rows' totals add up to what was measured. */
  attribute(items: CostItem[], elapsed: number) {
    const { weights } = this.weights(items);
    const total = weights.reduce((a, b) => a + b, 0);
    if (!(total > 0)) return;
    items.forEach((item, i) => this.record(item.key, elapsed * weights[i] / total));
  }
}

/** Splits each chunk (row indices, in order) into runs costing at most `cap`, so one
 * uncancellable job stays near one worker startup. A row is never divided: a single
 * row over the cap is a chunk of its own. Deterministic given its inputs. */
export function capChunks(chunks: number[][], weights: number[], cap: number): number[][] {
  const out: number[][] = [];
  for (const chunk of chunks) {
    let run: number[] = [], cost = 0;
    for (const i of chunk) {
      if (run.length && cost + weights[i] > cap) { out.push(run); run = []; cost = 0; }
      run.push(i); cost += weights[i];
    }
    if (run.length) out.push(run);
  }
  return out;
}
