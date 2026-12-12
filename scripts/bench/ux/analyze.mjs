// Turns one measured gesture into metrics, verdicts and a bottleneck diagnosis.
export const pct = (xs, p) => { if (!xs.length) return null; const s = [...xs].sort((a, b) => a - b); return s[Math.min(s.length - 1, Math.floor(p * s.length))]; };
export const median = xs => pct(xs, 0.5);
export const round = (x, d = 1) => x == null || !Number.isFinite(x) ? null : +x.toFixed(d);
const max = xs => xs.length ? Math.max(...xs) : null;
const sum = xs => xs.reduce((a, b) => a + b, 0);

// [good, ok]: above ok is poor. Frame budgets follow the display (vsync).
export const BUDGETS = {
  presentedP95: [50, 100],     // ms, input -> presented frame (Chrome EventLatency)
  droppedPct: [5, 15],         // % compositor frames dropped during the gesture
  keyPaint: [100, 200],        // ms, worst keystroke -> next paint (INP good/poor lines are 200/500)
  editToGraph: [300, 1000],    // ms, last keystroke -> final graph
  settle: [500, 1500],         // ms, last input -> final graph
  visualSettle: [500, 1500],   // ms, last input -> screen stops changing
  blankPct: [5, 20],           // % frames where sampled geometry leaves the view uncovered
  flicker: [0, 1],             // frames jumping away from the final picture
  freshMismatchPct: [0.5, 2],  // % of plot differing from a fresh render of the same state
  stalePct: [0.5, 2],          // % of plot that changes on a no-op redraw (a missed repaint left the screen stale)
  idleJobsPerSec: [0, 1],      // engine jobs per second with no input
  idleDrawsPerSec: [0, 2],     // canvas redraws per second with no input
  keepUpPct: [90, 60],         // % of document states asked for (slider values, keystrokes) that reached the screen
  stateLagP95: [100, 250],     // ms, a document state being asked for -> first drawn
};
const HIGHER_IS_BETTER = new Set(['keepUpPct']);
export function verdict(key, value) {
  const b = BUDGETS[key];
  if (!b || value == null) return '';
  const [good, ok] = b;
  if (HIGHER_IS_BETTER.has(key)) return value >= good ? 'good' : value >= ok ? 'ok' : 'poor';
  return value <= good ? 'good' : value <= ok ? 'ok' : 'poor';
}
export const worst = levels => ['poor', 'ok', 'good'].find(l => levels.includes(l)) ?? '';

function rafPacing(ticks, vsync) {
  const gaps = ticks.slice(1).map((t, i) => t - ticks[i]);
  if (!gaps.length) return {};
  const missed = sum(gaps.map(d => Math.max(0, Math.round(d / vsync) - 1)));
  return { rafFps: round(gaps.length / ((ticks.at(-1) - ticks[0]) / 1000)), rafDroppedPct: round(100 * missed / (gaps.length + missed)),
    frameP95: round(pct(gaps, 0.95)), frameMax: round(max(gaps)) };
}
const thirds = xs => [xs.slice(0, Math.ceil(xs.length / 3)), xs.slice(Math.floor(2 * xs.length / 3))];

/**
 * raw: page recording; trace: parseTrace() or null; perf: CDP metric deltas;
 * timedOut: settle wait expired; idle: [start, end] page ms of the idle tail.
 */
export function analyze({ raw, trace, perf, settledAt: settledPage, vsync, gesture, kind, idle }) {
  const timedOut = settledPage == null;
  const inputs = raw.inputs.filter(i => i.type !== 'resize' || kind === 'continuous');
  const continuous = inputs.filter(i => i.type === 'wheel' || (i.type === 'pointermove' && (i.buttons || gesture === 'hover')) || i.type === 'resize');
  const keys = inputs.filter(i => i.type === 'keydown');
  const first = inputs.length ? Math.min(...inputs.map(i => i.t)) : raw.t0;
  const last = Math.max(inputs.length ? Math.max(...inputs.map(i => i.t)) : raw.t0, raw.marks.gestureEnd ?? 0);
  const idleStart = idle?.[0] ?? raw.ticks.at(-1);
  const within = (t, a, b) => t >= a && t <= b;

  // Final graph: first frame after the last input from which every frame is settled.
  const settledFrames = raw.frames.filter(f => f.settled != null && within(f.ts, last, idleStart)).sort((a, b) => a.ts - b.ts);
  let settledAt = null;
  for (let i = settledFrames.length - 1; i >= 0 && settledFrames[i].settled; i--) settledAt = settledFrames[i].ts;
  // Already final by the next frame: no recorded frame falls in the window, so use the page's own check.
  if (settledAt == null && !timedOut) settledAt = settledPage;
  if (timedOut) settledAt = null;
  const end = settledAt ?? idleStart;

  // --- presentation (Chrome's own accounting), with rAF/draw proxies as fallback ---
  const gestureLatency = trace?.latency.filter(l => within(l.start, first - 5, last + 5)) ?? [];
  const presented = gestureLatency.map(l => l.ms);
  const compositor = trace?.frames.filter(f => within(f.t, first, last + vsync)) ?? [];
  const droppedFrames = compositor.filter(f => f.state === 'STATE_DROPPED').length;
  const partialFrames = compositor.filter(f => f.state === 'STATE_PRESENTED_PARTIAL').length;
  const drawn = raw.frames.filter(f => f.draws || f.draws2d).sort((a, b) => a.firstDraw - b.firstDraw);
  const toDraw = continuous.map(i => { const f = drawn.find(f => f.firstDraw >= i.handled); return f ? f.firstDraw - i.t : null; }).filter(x => x != null);
  const [early, late] = thirds(presented.length ? gestureLatency.sort((a, b) => a.start - b.start).map(l => l.ms) : toDraw);

  // --- GPU, main thread, engine ---
  const gpu = drawn.filter(f => f.gpu != null && within(f.ts, first, end)).map(f => f.gpu);
  const loafs = raw.loafs.filter(l => within(l.start, first - 50, end));
  const culprits = new Map();
  for (const l of loafs) for (const s of l.scripts) {
    const k = `${s.name}${s.source ? ` (${s.source})` : ''}`;
    culprits.set(k, (culprits.get(k) ?? 0) + s.duration);
  }
  const jobs = raw.jobs.filter(j => within(j.sent, first, end));
  const rtt = jobs.filter(j => j.done != null && !j.killed).map(j => j.done - j.sent);
  const idleJobs = raw.jobs.filter(j => within(j.sent, idleStart, idle?.[1] ?? idleStart));
  const idleSpan = Math.max(0.001, ((idle?.[1] ?? idleStart) - idleStart) / 1000);
  const idleDraws = raw.frames.filter(f => (f.draws || f.draws2d) && within(f.ts, idleStart, idle?.[1] ?? idleStart)).length;
  const idleUpdates = raw.frames.filter(f => f.update && within(f.ts, idleStart, idle?.[1] ?? idleStart)).length;
  // App-side spans ("locus:unpack" etc. from performance.measure under ?perf): total ms, bytes and objects per name.
  const spans = {};
  for (const e of (raw.measures ?? []).filter(e => within(e.start, first, end))) {
    const s = (spans[e.name.slice(6)] ??= { n: 0, ms: 0, bytes: 0, objects: 0 });
    s.n++; s.ms += e.duration; s.bytes += e.bytes; s.objects += e.objects;
  }
  const spanMs = name => spans[name] ? round(spans[name].ms, 2) : null;
  const byAction = {};
  for (const j of jobs) byAction[j.op ?? j.action] = (byAction[j.op ?? j.action] ?? 0) + 1;

  // --- geometry staleness (2D) and graph update rate ---
  const geo = raw.frames.filter(f => f.cov != null && within(f.ts, first, end));
  const updates = raw.frames.filter(f => f.update && within(f.ts, first, last)).map(f => f.ts).sort((a, b) => a - b);
  const marks = [first, ...updates, last], gaps = marks.slice(1).map((t, i) => t - marks[i]);
  const span = Math.max(0.001, (last - first) / 1000);

  const keyEvents = raw.events.filter(e => /^key|input/.test(e.name));
  const lastKey = keys.at(-1)?.t;
  const m = {
    // input -> pixels
    presentedP50: round(median(presented)), presentedP95: round(pct(presented, 0.95)), presentedMax: round(max(presented)),
    highLatencyEvents: gestureLatency.filter(l => l.high).length, inputEvents: gestureLatency.length || continuous.length,
    inputToDrawP95: round(pct(toDraw, 0.95)),
    latencyDrift: early.length > 2 && late.length > 2 ? round(median(late) - median(early)) : null,
    // smoothness
    droppedPct: compositor.length ? round(100 * droppedFrames / compositor.length) : null,
    partialPct: compositor.length ? round(100 * partialFrames / compositor.length) : null,
    ...rafPacing(raw.ticks.filter(t => within(t, first, last + vsync)), vsync),
    // GPU
    gpuP50: round(median(gpu), 2), gpuP95: round(pct(gpu, 0.95), 2), gpuMax: round(max(gpu), 2),
    gpuBusyPct: round(100 * sum(gpu) / Math.max(1, end - first)),
    // main thread (CDP counters are for the renderer main thread)
    // CDP counters cover ux.start() to settled, measured in seconds.
    mainBusyPct: perf ? round(100 * perf.TaskDuration * 1000 / Math.max(1, perf.wallMs)) : null,
    scriptMs: perf ? round(perf.ScriptDuration * 1000) : null, layoutMs: perf ? round(perf.LayoutDuration * 1000) : null,
    styleMs: perf ? round(perf.RecalcStyleDuration * 1000) : null, layouts: perf?.LayoutCount ?? null,
    blockingMs: round(sum(loafs.map(l => l.blocking))), longFrames: loafs.length, longestFrame: round(max(loafs.map(l => l.duration))),
    culprits: [...culprits].sort((a, b) => b[1] - a[1]).slice(0, 3).map(([name, ms]) => ({ name, ms: round(ms) })),
    // engine
    jobs: jobs.length, jobP50: round(median(rtt)), jobP95: round(pct(rtt, 0.95)), jobMax: round(max(rtt)),
    jobsKilled: jobs.filter(j => j.killed).length, workersSpawned: raw.workerEvents.filter(e => e.type === 'spawn').length,
    jobsByOperation: byAction,
    // main-thread cost of unpacking worker results (unpack ms per scene = unpackMs / unpackCount)
    unpackMs: spanMs('unpack'), unpackCount: spans.unpack?.n ?? null, unpackKB: spans.unpack ? round(spans.unpack.bytes / 1024) : null,
    unpackObjects: spans.unpack?.objects ?? null, materializeMs: spanMs('materialize'), materializeObjects: spans.materialize?.objects ?? null,
    spans,
    // geometry
    blankPct: geo.length ? round(100 * geo.filter(f => f.cov < 0.99).length / geo.length) : null,
    coarsePct: geo.length ? round(100 * geo.filter(f => f.scale > 2).length / geo.length) : null,
    updatesPerSec: round(updates.length / span), maxUpdateGap: updates.length || continuous.length ? round(max(gaps)) : null,
    // document states (slider values, keystrokes) requested vs drawn
    statesRequested: raw.docs.length,
    keepUpPct: raw.docs.length > 2 ? round(100 * raw.docs.filter(d => d.shown != null).length / raw.docs.length) : null,
    stateLagP95: round(pct(raw.docs.filter(d => d.shown != null).map(d => d.shown - d.requested), 0.95)),
    // completion
    settle: settledAt == null || kind === 'discrete' ? null : round(settledAt - last),
    settleTimedOut: timedOut,
    keyPaint: keys.length ? round(Math.max(16, ...keyEvents.map(e => e.duration))) : null,
    keyPaintP75: keys.length ? round(pct(keyEvents.map(e => e.duration).concat(Array(Math.max(0, keys.length - keyEvents.length)).fill(16)), 0.75)) : null,
    editToGraph: kind === 'discrete' && settledAt != null && lastKey != null ? round(settledAt - lastKey) : null,
    // idle tail
    idleJobsPerSec: idle ? round(idleJobs.length / idleSpan) : null,
    idleDrawsPerSec: idle ? round(idleDraws / idleSpan) : null,
    idleUpdatesPerSec: idle ? round(idleUpdates / idleSpan) : null,
  };
  return m;
}

export function verdicts(m, kind) {
  const v = {
    latency: kind === 'continuous' ? verdict('presentedP95', m.presentedP95 ?? m.inputToDrawP95) : '',
    smoothness: kind !== 'discrete' ? verdict('droppedPct', m.droppedPct ?? m.rafDroppedPct) : '',
    keyPaint: verdict('keyPaint', m.keyPaint),
    editToGraph: kind === 'discrete' ? (m.settleTimedOut ? 'poor' : verdict('editToGraph', m.editToGraph)) : '',
    settle: kind !== 'discrete' ? (m.settleTimedOut ? 'poor' : verdict('settle', m.settle)) : '',
    blank: verdict('blankPct', m.blankPct),
    idle: worst([verdict('idleJobsPerSec', m.idleJobsPerSec), verdict('idleDrawsPerSec', m.idleDrawsPerSec)]),
    keepUp: verdict('keepUpPct', m.keepUpPct),
    stateLag: m.statesRequested > 2 ? verdict('stateLagP95', m.stateLagP95) : '',
  };
  if (m.visual) Object.assign(v, {
    visualSettle: m.visual.stillChanging ? 'poor' : verdict('visualSettle', m.visual.visualSettle),
    flicker: verdict('flicker', m.visual.flicker),
    fresh: verdict('freshMismatchPct', m.visual.freshMismatchPct),
    stale: verdict('stalePct', m.visual.stalePct),
  });
  return v;
}

/** Name the bottleneck, so the fix goes to the right layer. */
export function diagnose(m, v, vsync) {
  const out = [];
  const slow = ['latency', 'smoothness', 'keyPaint'].some(k => v[k] === 'poor' || v[k] === 'ok');
  if (slow) {
    if (m.gpuP95 != null && m.gpuP95 > 0.75 * vsync) out.push(`GPU-bound: ${m.gpuP95} ms GPU per frame (p95) vs a ${round(vsync)} ms frame`);
    else if ((m.mainBusyPct ?? 0) > 50 || m.blockingMs > 100)
      out.push(`main thread ${m.mainBusyPct}% busy, ${m.blockingMs} ms blocking${m.culprits.length ? `: ${m.culprits.map(c => `${c.name} ${c.ms} ms`).join(', ')}` : ''}`);
    else out.push(`presentation stalls with idle main thread and GPU timer (shader compile, GPU process or compositor)`);
  }
  if (v.settle === 'poor' || v.editToGraph === 'poor' || v.visualSettle === 'poor') {
    if (m.settleTimedOut) out.push(`never settles${m.unsettled ? ` (${m.unsettled})` : ''}: ${m.jobs} engine jobs, ${m.updatesPerSec} graph updates/s${m.visual?.stillChanging ? ', screen still changing' : ''}`);
    else if (m.jobP95 != null) out.push(`engine: job p95 ${m.jobP95} ms (${Object.entries(m.jobsByOperation).map(([k, n]) => `${n} ${k}`).join(', ')})`);
  }
  if (m.jobsKilled > 2) out.push(`${m.jobsKilled} running jobs killed (worker terminated and respawned)`);
  if (v.blank === 'poor') out.push(`geometry trails the view: ${m.blankPct}% of frames uncovered, longest gap between graph updates ${m.maxUpdateGap} ms`);
  if (v.idle === 'poor' || v.idle === 'ok') out.push(`busy while idle: ${m.idleJobsPerSec} jobs/s, ${m.idleDrawsPerSec} redraws/s, ${m.idleUpdatesPerSec} graph updates/s`);
  if (m.latencyDrift != null && m.latencyDrift > 2 * vsync) out.push(`lag accumulates: latency ${m.latencyDrift} ms higher at the end of the gesture than the start`);
  if (v.flicker === 'poor') out.push(`flicker: the picture jumped away from its final state ${m.visual.flicker}x (up to ${m.visual.worstJumpPct}% of the plot)`);
  if (v.stale === 'poor' || v.stale === 'ok') out.push(`stale screen: a no-op redraw changed ${m.visual.stalePct}% of the plot (a repaint was missed)`);
  if (m.visual?.freshLoadStalePct > 0.5) out.push(`a fresh load of this state showed a stale screen until repainted (${m.visual.freshLoadStalePct}% of the plot)`);
  if (v.fresh === 'poor' || v.fresh === 'ok') out.push(`final picture differs from a fresh render by ${m.visual.freshMismatchPct}% of the plot: ${m.visual.mismatchImages}`);
  if (v.keepUp === 'poor' || v.stateLag === 'poor') out.push(`only ${m.keepUpPct}% of ${m.statesRequested} requested states reached the screen, p95 ${m.stateLagP95} ms late`);
  return out;
}
