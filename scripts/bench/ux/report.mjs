import { median, round, worst } from './analyze.mjs';

// Metrics compared between builds, with the smallest change that counts (noise floor).
export const KEY_METRICS = [
  ['presentedP95', 'ms', 8], ['droppedPct', '%', 5], ['gpuP95', 'ms', 2], ['mainBusyPct', '%', 5], ['blockingMs', 'ms', 16],
  ['settle', 'ms', 50], ['keyPaint', 'ms', 8], ['editToGraph', 'ms', 50], ['blankPct', '%', 3], ['jobP95', 'ms', 10],
  ['visual.visualSettle', 'ms', 80], ['visual.flicker', '', 1], ['keepUpPct', '%', 5], ['stateLagP95', 'ms', 16],
];
const HIGHER_IS_BETTER = new Set(['keepUpPct']);
export const get = (m, path) => path.split('.').reduce((o, k) => o?.[k], m);

/** Median over runs for numbers, any() for flags, first value for the rest; spread kept per metric. */
export function combine(list) {
  const out = {}, spread = {};
  for (const key of Object.keys(list[0])) {
    const values = list.map(m => m[key]);
    if (values.every(v => v == null || typeof v === 'number')) {
      const xs = values.filter(v => v != null);
      out[key] = xs.length ? median(xs) : null;
      if (xs.length > 1) spread[key] = [Math.min(...xs), Math.max(...xs)];
    } else if (values.every(v => v == null || typeof v === 'boolean')) out[key] = values.some(Boolean);
    else out[key] = values.find(v => v != null) ?? null;
  }
  return { metrics: out, spread };
}

/** Metrics whose run-to-run range exceeds half their median: treat their deltas with suspicion. */
export const unstable = (metrics, spread) => KEY_METRICS.map(([k]) => k)
  .filter(k => spread[k] && Math.abs(metrics[k] ?? 0) > 5 && (spread[k][1] - spread[k][0]) > 0.5 * Math.abs(metrics[k]));

// Bootstrap 95% CI of median(b) - median(a).
export function bootstrap(a, b, n = 2000) {
  if (a.length < 2 || b.length < 2) return null;
  const pick = xs => Array.from(xs, () => xs[Math.floor(Math.random() * xs.length)]);
  const diffs = Array.from({ length: n }, () => median(pick(b)) - median(pick(a))).sort((x, y) => x - y);
  return [diffs[Math.floor(0.025 * n)], diffs[Math.floor(0.975 * n)]];
}

export function compareRuns(aRuns, bRuns) {
  const rows = [];
  for (const [key, unit, floor] of KEY_METRICS) {
    const a = aRuns.map(r => get(r, key)).filter(v => v != null), b = bRuns.map(r => get(r, key)).filter(v => v != null);
    if (!a.length || !b.length) continue;
    const diff = median(b) - median(a), ci = bootstrap(a, b);
    if (Math.abs(diff) <= Math.max(floor, Math.abs(median(a)) * 0.1)) continue;
    const significant = ci ? ci[0] > 0 || ci[1] < 0 : false;
    const worse = HIGHER_IS_BETTER.has(key) ? diff < 0 : diff > 0;
    rows.push({ key, unit, a: round(median(a), 2), b: round(median(b), 2), diff: round(diff, 2), ci: ci?.map(x => round(x, 1)), significant, worse });
  }
  return rows;
}

// ---- terminal output ----
const f = (x, unit = '') => x == null ? '–' : `${x}${unit}`;
const mark = level => level === 'poor' ? '✗' : level === 'ok' ? '~' : level === 'good' ? '✓' : '';
export function printRow(r, vsync, verbose) {
  const { metrics: m, verdicts: v, diagnosis } = r;
  const parts = [`${r.gesture.padEnd(11)} ${mark(r.overall) || ' '}`];
  if (r.kind === 'discrete') parts.push(`key→paint ${f(m.keyPaint, ' ms')}${mark(v.keyPaint)}`, `edit→graph ${m.settleTimedOut ? '>timeout' : f(m.editToGraph, ' ms')}${mark(v.editToGraph)}`);
  else parts.push(`latency p95 ${f(m.presentedP95 ?? m.inputToDrawP95, ' ms')}${mark(v.latency)}`, `dropped ${f(m.droppedPct ?? m.rafDroppedPct, '%')}${mark(v.smoothness)}`,
    `settle ${m.settleTimedOut ? '>timeout' : f(m.settle, ' ms')}${mark(v.settle)}`);
  if (m.keepUpPct != null) parts.push(`states shown ${m.keepUpPct}%${mark(v.keepUp)} lag ${f(m.stateLagP95, ' ms')}${mark(v.stateLag)}`);
  parts.push(`GPU ${f(m.gpuP95, ' ms')}`, `main ${f(m.mainBusyPct, '%')}`, `jobs ${m.jobs}${m.jobsKilled ? ` (${m.jobsKilled} killed)` : ''}`);
  if (m.unpackMs != null) parts.push(`unpack ${m.unpackMs} ms/${m.unpackCount} (${m.unpackKB} KB, ${m.unpackObjects} objs)${m.materializeMs != null ? ` + lazy ${m.materializeMs} ms` : ''}`);
  if (m.blankPct != null && r.kind !== 'discrete') parts.push(`blank ${m.blankPct}%${mark(v.blank)}`);
  if (m.visual) parts.push(`screen settle ${m.visual.stillChanging ? 'never' : f(m.visual.visualSettle, ' ms')}${mark(v.visualSettle)}`,
    `flicker ${m.visual.flicker}${mark(v.flicker)}`, m.visual.freshMismatchPct != null ? `vs fresh ${m.visual.freshMismatchPct}%${mark(v.fresh)}` : '',
    m.visual.stalePct ? `stale ${m.visual.stalePct}%${mark(v.stale)}` : '');
  if (v.idle && v.idle !== 'good') parts.push(`idle ${mark(v.idle)}`);
  console.log('  ' + parts.filter(Boolean).join('  '));
  if (r.unstable?.length && verbose) console.log(`              unstable across runs: ${r.unstable.join(', ')}`);
  for (const d of diagnosis) console.log(`              → ${d}`);
}

export function printComparison(label, rows) {
  if (!rows.length) return console.log(`  ${label}: no change beyond noise`);
  console.log(`  ${label}:`);
  for (const r of rows) console.log(`      ${r.key.padEnd(20)} ${f(r.a)} → ${f(r.b)} ${r.unit}  ${r.worse ? '▲ worse' : '▼ better'}${r.ci ? `  95% CI [${r.ci[0]}, ${r.ci[1]}]` : ''}${r.significant ? '' : '  (not significant)'}`);
}

export const overall = v => worst(Object.values(v));
