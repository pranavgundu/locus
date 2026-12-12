// Chrome's own frame and input accounting, from a trace:
//   EventLatency      hardware input timestamp -> frame presentation, per input event
//   PipelineReporter  every compositor frame, marked presented / partially presented / dropped
// Both are what Chrome uses for its own smoothness and responsiveness metrics.
const CORE = ['benchmark', 'blink.user_timing'];
const DETAIL = ['devtools.timeline', 'disabled-by-default-devtools.timeline', 'disabled-by-default-devtools.timeline.frame',
  'v8.execute', 'gpu', 'viz', 'cc', 'input', 'toplevel', 'disabled-by-default-devtools.screenshot'];

export async function startTrace(cdp, detailed = false) {
  const events = [];
  const onData = e => events.push(...e.value);
  cdp.on('Tracing.dataCollected', onData);
  await cdp.send('Tracing.start', { traceConfig: { includedCategories: detailed ? [...CORE, ...DETAIL] : CORE }, transferMode: 'ReportEvents' });
  return async () => {
    const done = new Promise(resolve => cdp.once('Tracing.tracingComplete', resolve));
    await cdp.send('Tracing.end');
    await done;
    cdp.off('Tracing.dataCollected', onData);
    return events;
  };
}

// Trace timestamps are µs on the browser's monotonic clock; performance.now() is ms
// from the page's time origin. The `bench-ux:start` mark ties the two together.
export function parseTrace(events, pageStart) {
  const mark = events.find(e => e.name === 'bench-ux:start');
  if (!mark) return null;
  const toPage = ts => (ts - mark.ts) / 1000 + pageStart;
  const pid = mark.pid;

  const open = new Map(), latency = [];
  for (const e of events) {
    if (e.name !== 'EventLatency') continue;
    const key = `${e.pid}:${e.id2?.local ?? e.id}`;
    if (e.ph === 'b') open.set(key, e);
    else if (e.ph === 'e' && open.has(key)) {
      const b = open.get(key);
      open.delete(key);
      const info = b.args?.event_latency ?? {};
      latency.push({ type: info.event_type ?? 'unknown', start: toPage(b.ts), ms: (e.ts - b.ts) / 1000, high: !!info.has_high_latency });
    }
  }

  // The renderer's compositor reports every frame. Use the frame source with the
  // most reports: it is the page itself rather than a browser UI surface.
  const reports = events.filter(e => e.name === 'PipelineReporter' && e.ph === 'b' && e.args?.frame_reporter);
  const bySource = new Map();
  for (const e of reports) {
    const key = `${e.pid}:${e.args.frame_reporter.frame_source}`;
    if (!bySource.has(key)) bySource.set(key, []);
    bySource.get(key).push(e);
  }
  const main = [...bySource.values()].sort((a, b) => b.length - a.length)[0] ?? [];
  const frames = main.map(e => ({ t: toPage(e.ts), state: e.args.frame_reporter.state, smooth: !!e.args.frame_reporter.affects_smoothness }));
  return { latency, frames, rendererPid: pid };
}

export const traceFile = events => JSON.stringify({ traceEvents: events });
