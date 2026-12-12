// Injected into every benchmark page before the app loads (Playwright addInitScript).
// Self-contained: it is serialized, so it may not reference anything outside itself.
export function instrument() {
  const ux = (window.__ux = { recording: false });
  const nativeRaf = window.requestAnimationFrame.bind(window);
  const frames = new Map();
  let frameTs = 0, ticks = [], inputs = [], loafs = [], events = [], jobs = [], workerEvents = [], marks = {}, measures = [];
  let t0 = 0, baseScale = 1, shown = null, docs = new Map(), lastRows = null;
  const frame = ts => {
    let f = frames.get(ts);
    if (!f) frames.set(ts, (f = { ts, draws: 0, draws2d: 0, firstDraw: 0, gpu: null }));
    return f;
  };
  // Tag every rAF callback with its frame so canvas draws can be attributed.
  window.requestAnimationFrame = cb => nativeRaf(ts => { frameTs = ts; cb(ts); });

  // ---- WebGL draws and GPU time ----
  const timers = new WeakMap(), pending = [];
  const timer = gl => {
    if (!timers.has(gl)) timers.set(gl, { ext: gl.getExtension('EXT_disjoint_timer_query_webgl2'), active: false });
    return timers.get(gl);
  };
  const gl2 = WebGL2RenderingContext.prototype;
  for (const name of ['drawArrays', 'drawElements', 'drawArraysInstanced', 'drawElementsInstanced', 'drawRangeElements']) {
    const original = gl2[name];
    gl2[name] = function (...args) {
      ux.lastDraw = performance.now();
      const f = frame(frameTs);
      f.draws++;
      if (!f.firstDraw) f.firstDraw = performance.now();
      const t = timer(this);
      if (t.ext && !t.active) {
        const gl = this, query = gl.createQuery();
        gl.beginQuery(t.ext.TIME_ELAPSED_EXT, query);
        t.active = true;
        // A paint issues all its draws synchronously; close the query after it.
        queueMicrotask(() => { gl.endQuery(t.ext.TIME_ELAPSED_EXT); t.active = false; pending.push({ gl, query, ext: t.ext, f }); });
      }
      return original.apply(this, args);
    };
  }
  // Programs still compiling in parallel (KHR_parallel_shader_compile): a page drawing
  // a placeholder for them is not final. A program leaves the set once the page sees
  // it complete or deletes it, so an app that never polls again never settles.
  const compiling = new Set(), COMPLETION_STATUS_KHR = 0x91B1;
  const getProgramParameter = gl2.getProgramParameter, deleteProgram = gl2.deleteProgram;
  gl2.getProgramParameter = function (program, pname) {
    const value = getProgramParameter.call(this, program, pname);
    if (pname === COMPLETION_STATUS_KHR) value ? compiling.delete(program) : compiling.add(program);
    else if (pname === this.LINK_STATUS) compiling.delete(program);
    return value;
  };
  gl2.deleteProgram = function (program) { compiling.delete(program); return deleteProgram.call(this, program); };
  ux.compiling = () => compiling.size;
  // 2D canvases (grid, labels, trace dot) count as redraws too.
  const c2d = CanvasRenderingContext2D.prototype;
  for (const name of ['fillRect', 'clearRect', 'stroke', 'fill', 'fillText', 'drawImage']) {
    const original = c2d[name];
    c2d[name] = function (...args) {
      ux.lastDraw = performance.now();
      const f = frame(frameTs);
      if (!f.draws2d++ && !f.firstDraw) f.firstDraw = performance.now();
      return original.apply(this, args);
    };
  }
  const pollGpu = () => {
    for (let i = pending.length - 1; i >= 0; i--) {
      const { gl, query, ext, f } = pending[i];
      if (gl.isContextLost()) { pending.splice(i, 1); continue; }
      if (!gl.getQueryParameter(query, gl.QUERY_RESULT_AVAILABLE)) continue;
      if (!gl.getParameter(ext.GPU_DISJOINT_EXT)) f.gpu = (f.gpu ?? 0) + gl.getQueryParameter(query, gl.QUERY_RESULT) / 1e6;
      gl.deleteQuery(query);
      pending.splice(i, 1);
    }
  };

  // ---- engine workers: jobs, round trips, cancellations ----
  const NativeWorker = window.Worker;
  let workerSeq = 0;
  window.Worker = class extends NativeWorker {
    constructor(...args) {
      super(...args);
      this.__ux = { n: ++workerSeq, open: new Map() };
      if (ux.recording) workerEvents.push({ type: 'spawn', t: performance.now() });
      this.addEventListener('message', ({ data }) => {
        const job = data && typeof data.id === 'number' && this.__ux.open.get(data.id);
        if (!job) return;
        this.__ux.open.delete(data.id);
        job.done = performance.now();
        job.ok = data.error === undefined;
      });
    }
    postMessage(message, ...rest) {
      if (message && typeof message.id === 'number') {
        const job = { action: message.action, op: message.request?.operation, sent: performance.now(), done: null, ok: null, killed: false };
        this.__ux.open.set(message.id, job);
        if (ux.recording) jobs.push(job);
      }
      return super.postMessage(message, ...rest);
    }
    terminate() {
      const t = performance.now();
      for (const job of this.__ux.open.values()) { job.killed = true; job.done = t; }
      this.__ux.open.clear();
      if (ux.recording) workerEvents.push({ type: 'terminate', t });
      return super.terminate();
    }
  };

  // ---- how far displayed geometry lags the view (2D) ----
  const geometry = () => {
    const { useGraph, useScene } = window.__locus;
    const g = useGraph.getState(), r = useScene.getState().result;
    if (g.mode !== '2d' || r?.mode !== '2d' || !r.bounds) return null;
    const v = g.view, b = r.bounds;
    const ix = Math.max(0, Math.min(v.xMax, b.x_max) - Math.max(v.xMin, b.x_min));
    const iy = Math.max(0, Math.min(v.yMax, b.y_max) - Math.max(v.yMin, b.y_min));
    return { cov: (ix * iy) / ((v.xMax - v.xMin) * (v.yMax - v.yMin)), scale: (b.x_max - b.x_min) / (v.xMax - v.xMin) };
  };

  const tick = ts => {
    frameTs = ts;
    const f = frame(ts);
    const hooks = window.__locus;
    if (ux.recording) {
      ticks.push(ts);
      if (hooks) {
        const geo = geometry(), result = hooks.useScene.getState().result;
        if (geo) { f.cov = geo.cov; f.scale = geo.scale / baseScale; }
        f.update = result !== shown;
        // Which document states were asked for, and when each first reached the screen.
        const rows = hooks.useGraph.getState().rows;
        if (rows !== lastRows) {
          lastRows = rows;
          const key = JSON.stringify(hooks.buildDocument(rows).expressions);
          if (!docs.has(key)) docs.set(key, { requested: ts, shown: null });
        }
        if (f.update && result) {
          const doc = docs.get(JSON.stringify(result.doc.expressions));
          if (doc && doc.shown == null) doc.shown = ts;
        }
        shown = result;
        f.settled = ux.settled();
      }
    } else if (frames.size > 240) frames.delete(frames.keys().next().value);
    pollGpu();
    nativeRaf(tick);
  };
  nativeRaf(tick);

  // ---- input and browser timing APIs ----
  const recordInput = e => {
    if (ux.recording) inputs.push({ type: e.type, t: e.timeStamp, handled: performance.now(), buttons: e.buttons ?? 0 });
  };
  for (const type of ['wheel', 'pointermove', 'pointerdown', 'pointerup', 'keydown', 'resize'])
    addEventListener(type, recordInput, { capture: true, passive: true });
  const onLoaf = entries => { if (ux.recording) for (const e of entries) loafs.push({
    start: e.startTime, duration: e.duration, blocking: e.blockingDuration,
    render: e.renderStart ? e.startTime + e.duration - e.renderStart : 0,
    layout: e.styleAndLayoutStart ? e.startTime + e.duration - e.styleAndLayoutStart : 0,
    scripts: e.scripts.map(s => ({ name: [s.invoker, s.sourceFunctionName].filter(Boolean).join(' ') || s.sourceURL || 'unknown',
      source: (s.sourceURL || '').split('/').slice(-2).join('/').replace(/\?.*$/, ''), duration: s.duration })),
  }); };
  const onEvent = entries => { if (ux.recording) for (const e of entries) events.push({
    name: e.name, start: e.startTime, duration: e.duration, delay: e.processingStart - e.startTime, processing: e.processingEnd - e.processingStart,
  }); };
  // App-side main-thread spans (performance.measure "locus:*", emitted under ?perf): unpack, materialize, ...
  const onMeasure = entries => { if (ux.recording) for (const e of entries) if (e.name.startsWith('locus:'))
    measures.push({ name: e.name, start: e.startTime, duration: e.duration, bytes: e.detail?.bytes ?? 0, objects: e.detail?.objects ?? 0 }); };
  const measureObserver = new PerformanceObserver(list => onMeasure(list.getEntries()));
  measureObserver.observe({ type: 'measure' });
  const loafObserver = new PerformanceObserver(list => onLoaf(list.getEntries()));
  loafObserver.observe({ type: 'long-animation-frame' });
  const eventObserver = new PerformanceObserver(list => onEvent(list.getEntries()));
  eventObserver.observe({ type: 'event', durationThreshold: 16 });

  // ---- control API used by the runner ----
  ux.start = () => {
    const geo = window.__locus && geometry();
    baseScale = geo?.scale || 1;
    ticks = []; inputs = []; loafs = []; events = []; jobs = []; workerEvents = []; marks = {}; measures = [];
    shown = window.__locus?.useScene.getState().result ?? null;
    docs = new Map(); lastRows = window.__locus?.useGraph.getState().rows ?? null;
    frames.clear();
    t0 = performance.now();
    performance.mark('bench-ux:start');
    marks.start = t0;
    ux.recording = true;
  };
  ux.mark = name => { marks[name] = performance.now(); };
  ux.stop = () => {
    onLoaf(loafObserver.takeRecords());
    onEvent(eventObserver.takeRecords());
    onMeasure(measureObserver.takeRecords());
    ux.recording = false;
    return { t0, timeOrigin: performance.timeOrigin, ticks, inputs, loafs, events, marks, workerEvents, measures,
      jobs: jobs.map(j => ({ ...j })), docs: [...docs.values()], frames: [...frames.values()].filter(f => f.ts >= t0 - 50) };
  };
  // Why the page is not final yet, or null once it is: the scene answers the current
  // document, nothing is computing or compiling, and the sampled window covers the view.
  ux.unsettled = () => {
    const { useGraph, useScene, buildDocument, needsSampling, cubeHalf } = window.__locus;
    const g = useGraph.getState(), s = useScene.getState(), r = s.result;
    if (!r) return 'no scene yet';
    if (s.busy) return 'scene busy';
    if (r.mode !== g.mode) return 'scene is for the other mode';
    if (compiling.size) return `${compiling.size} shader program(s) still compiling`;
    if (JSON.stringify(r.doc.expressions) !== JSON.stringify(buildDocument(g.rows).expressions)) return 'scene is for an older document';
    // Shader-drawn implicit rows are evaluated per pixel and keep "partial" by design.
    const partial = [...r.rows.values()].filter(row => row.graph?.quality === 'partial' && !row.graph.implicit_shader);
    if (partial.length) return `${partial.length} row(s) still partial`;
    if (g.mode === '3d' ? Math.abs(r.bounds.x_max - cubeHalf(g.camera.zoom)) >= 1e-9 * r.bounds.x_max : needsSampling(g.view, r.bounds)) return 'sampled window does not cover the view';
    return null;
  };
  ux.settled = () => ux.unsettled() === null;
  ux.waitSettled = (timeout = 15000) => new Promise(resolve => {
    const start = performance.now();
    const check = () => {
      if (window.__locus && ux.settled()) return resolve(performance.now());
      if (performance.now() - start > timeout) return resolve(null);
      nativeRaf(check);
    };
    check();
  });
  ux.vsync = async () => {
    const ts = [];
    for (let i = 0; i < 61; i++) ts.push(await new Promise(nativeRaf));
    const d = ts.slice(1).map((t, i) => t - ts[i]).sort((a, b) => a - b);
    return d[d.length >> 1];
  };
  ux.gpu = () => {
    const gl = document.createElement('canvas').getContext('webgl2');
    const info = gl?.getExtension('WEBGL_debug_renderer_info');
    return { renderer: info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : 'unknown', timerQuery: !!gl?.getExtension('EXT_disjoint_timer_query_webgl2') };
  };
  // A change too small to see. If the picture changes, the screen was stale (a missed repaint).
  ux.nudge = () => {
    const g = window.__locus.useGraph.getState();
    if (g.mode === '3d') g.setCamera({ ...g.camera, azimuth: g.camera.azimuth + 1e-9 });
    else { const v = g.view, e = (v.xMax - v.xMin) * 1e-9; g.setView({ xMin: v.xMin + e, xMax: v.xMax + e, yMin: v.yMin, yMax: v.yMax }); }
  };
  ux.rowErrors = () => [...(window.__locus.useScene.getState().result?.rows.values() ?? [])].filter(r => r.error).map(r => `${r.id}: ${r.error}`);
}

// Runs in a separate analyzer page: decodes screenshots and reduces each to a
// small luminance grid over the plot, so frames can be diffed in Node.
export async function decodeFrames({ frames, crop, gridWidth }) {
  const out = [];
  let canvas, ctx;
  for (const { data, type } of frames) {
    const bitmap = await createImageBitmap(await (await fetch(`data:${type};base64,${data}`)).blob());
    const sx = bitmap.width * crop.x, sy = bitmap.height * crop.y, sw = bitmap.width * crop.w, sh = bitmap.height * crop.h;
    const w = gridWidth, h = Math.max(1, Math.round(gridWidth * sh / sw));
    if (!canvas || canvas.width !== w || canvas.height !== h) { canvas = new OffscreenCanvas(w, h); ctx = canvas.getContext('2d', { willReadFrequently: true }); }
    ctx.drawImage(bitmap, sx, sy, sw, sh, 0, 0, w, h);
    const px = ctx.getImageData(0, 0, w, h).data, lum = new Array(w * h);
    for (let i = 0; i < w * h; i++) lum[i] = (px[4 * i] * 54 + px[4 * i + 1] * 183 + px[4 * i + 2] * 19) >> 8;
    out.push(lum);
    bitmap.close();
  }
  return out;
}
