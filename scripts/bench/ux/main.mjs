// User-experience benchmark: drives the real app in Chrome on the real GPU with
// real input, and measures what the user sees and feels instead of engine time.
//
// Per scenario (one per graph family) x gesture (zoom, pinch, wheel, pan, fling,
// hover, orbit, resize, list scroll, slider drag, playback, typing, undo):
//   input -> presented frame   Chrome EventLatency (hardware timestamp to pixels)
//   smoothness                 Chrome compositor frames presented / dropped, rAF pacing
//   GPU                        GPU time per drawn frame (WebGL timer queries)
//   main thread                busy %, script/layout/style ms, long frames and the scripts in them
//   engine                     worker jobs, round trips, jobs killed by cancellation
//   geometry                   frames with the view uncovered or >2x coarse, graph updates/s
//   completion                 settle time, key -> paint, edit -> final graph, playback fps
//   idle                       jobs and redraws per second after everything should be done
//   screen (visual run)        screen settle, flicker, speed-index-style progress, and the
//                              final picture compared with a fresh render of the same state
//   memory                     JS heap growth across repeated gestures
// Every row gets a verdict against BUDGETS (analyze.mjs) and, when it fails, a
// diagnosis naming the bottleneck (GPU, main thread, engine, presentation).
//
//   bun run wasm && bun run bench:ux                     everything, production build, laptop profile
//   bun run bench:ux -- --quick                          5 core gestures, 2 runs, no visual pass
//   bun run bench:ux -- --only implicit --gestures zoom-out,pan --runs 5
//   bun run bench:ux -- --expr '<latex>'                 add a scenario
//   bun run bench:ux -- --query tiles                    open every page with ?perf&tiles (any flag the app reads)
//   bun run bench:ux -- --profile all                    laptop, 4k and lowend (4x CPU, 1x DPR)
//   bun run bench:ux -- --compare HEAD                   A/B against a git ref, interleaved runs, 95% CIs
//   bun run bench:ux -- --compare http://host:port       ... or against another running build
//   bun run bench:ux -- --baseline target/bench-ux/before.json
//   bun run bench:ux -- --trace target/bench-ux/traces   detailed Chrome traces (ui.perfetto.dev)
//   bun run bench:ux -- --dev | --headed | --chromium
//
// Results: --out (default target/bench-ux/latest.json). Compare on one machine,
// plugged in, with nothing heavy running.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { instrument } from './page.js';
import { GESTURES, sleep } from './gestures.mjs';
import { startTrace, parseTrace, traceFile } from './trace.mjs';
import { startScreencast, decode, visualMetrics, screenshotMismatch, waitStable } from './visual.mjs';
import { analyze, verdicts, diagnose, round } from './analyze.mjs';
import { combine, unstable, compareRuns, printRow, printComparison, overall } from './report.mjs';

const { values: opt } = parseArgs({ options: {
  dev: { type: 'boolean', default: false }, 'skip-build': { type: 'boolean', default: false },
  headed: { type: 'boolean', default: false }, chromium: { type: 'boolean', default: false },
  profile: { type: 'string', default: 'laptop' }, size: { type: 'string' }, dpr: { type: 'string' }, cpu: { type: 'string' },
  runs: { type: 'string' }, quick: { type: 'boolean', default: false }, visual: { type: 'boolean', default: true },
  only: { type: 'string' }, gestures: { type: 'string' }, query: { type: 'string', default: '' }, expr: { type: 'string', multiple: true, default: [] },
  idle: { type: 'string', default: '1000' }, timeout: { type: 'string', default: '10000' },
  compare: { type: 'string' }, baseline: { type: 'string' }, trace: { type: 'string' },
  out: { type: 'string', default: 'target/bench-ux/latest.json' },
  strict: { type: 'boolean', default: false }, verbose: { type: 'boolean', short: 'v', default: false },
  help: { type: 'boolean', short: 'h', default: false },
}, allowNegative: true });
if (opt.help) {
  console.log((await readFile(new URL(import.meta.url), 'utf8')).split('\n').filter(l => l.startsWith('//')).map(l => l.slice(3)).join('\n'));
  process.exit(0);
}
const root = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
process.chdir(root);
const runs = Math.max(1, Number(opt.runs ?? (opt.quick ? 2 : 3)));
const visual = opt.visual && !opt.quick;
const idleMs = Number(opt.idle), settleTimeout = Number(opt.timeout);

// ---- scenarios: one per graph family. Add families instead of tuning one case. ----
const L = String.raw;
const INKS = ['oxblood', 'prussian', 'forest', 'ochre', 'plum', 'ink'];
const row = (latex, i, extra = {}) => ({ id: `ux${i}`, kind: 'expression', latex, color: INKS[i % INKS.length],
  hidden: false, lineStyle: 'solid', lineWidth: 2.5, opacity: 1, ...extra });
const rows = (...items) => items.map((item, i) => typeof item === 'string' ? row(item, i) : row(item.latex, i, item.extra));
const chars = s => [...s];
// Generated many-row documents: families cycle so a document is a mix, not one tuned curve.
const TEMPLATES = [
  k => L`y=\sin\left(x+${k / 7}\right)+${(k % 9) / 4}`,
  k => L`y=${(k % 5) + 1}x^{2}-${k / 20}`,
  k => L`x^{2}+y^{2}=${1 + (k % 11)}`,
  k => L`\left(${1 + (k % 4)}\cos\left(t\right),${1 + (k % 3)}\sin\left(${2 + (k % 3)}t\right)\right)`,
  k => L`r=${1 + (k % 6)}+\cos\left(${1 + (k % 5)}\theta\right)`,
  k => L`y=\frac{${1 + (k % 5)}}{x+${k / 10}}`,
  k => L`y<\cos\left(x\right)+${k / 12}`,
  k => L`y=\left|x-${k / 15}\right|`,
];
const generated = n => rows(...Array.from({ length: n }, (_, k) => TEMPLATES[k % TEMPLATES.length](k)));
const slider = (name, v, min, max) => ({ latex: `${name}=${v}`, extra: { slider: { min, max, step: 0.1 } } });
const SCENARIOS = [
  { name: 'explicit', rows: rows('y=x^{2}'), typed: chars('y=x^2') },
  { name: 'discontinuous', rows: rows(L`y=\tan\left(x\right)`) },
  { name: 'implicit trig', rows: rows(L`\sin\left(x\right)+\sin\left(y\right)=\sin\left(xy\right)`), typed: chars('sin(x)+sin(y)=sin(xy)') },
  { name: 'implicit polynomial', rows: rows(L`\left(x^{2}+y^{2}-1\right)^{3}-x^{2}y^{3}=0`), span: 4 },
  { name: 'inequality', rows: rows(L`\sin\left(x\right)\cos\left(y\right)>0.3`), typed: chars('sin(x)cos(y)>0.3') },
  { name: 'parametric', rows: rows({ latex: L`\left(\cos\left(5t\right),\sin\left(3t\right)\right)`, extra: { domain: { min: '0', max: L`2\pi` } } }), span: 3 },
  { name: 'polar', rows: rows(L`r=\sin\left(5\theta\right)`), span: 3 },
  { name: 'slider sum', rows: rows({ latex: 'a=3', extra: { slider: { min: 1, max: 20, step: 1 } } }, L`y=\sum_{n=1}^{a}\frac{\sin\left(nx\right)}{n}`) },
  { name: '30 curves', rows: rows(...Array.from({ length: 30 }, (_, k) => L`y=\sin\left(x+${k / 5}\right)+${k / 10}`)) },
  { name: 'point list', rows: rows(L`P=\left[1...3000\right]`, L`\left(\frac{P}{300}\cos\left(P\right),\frac{P}{300}\sin\left(P\right)\right)`) },
  { name: 'surface 3d', mode: '3d', rows: rows(L`z=\sin\left(x\right)\cos\left(y\right)`) },
  { name: 'complex surface 3d', mode: '3d', rows: rows(L`f\left(a+bi\right)=a^{2}-b^{2}`), typed: chars('g(a+bi)=a^2+b^2') },
  { name: '50 graphs', rows: generated(50) },
  { name: '200 graphs', rows: generated(200) },
  { name: 'multi slider', rows: rows(
    slider('a', 1, 0, 5), slider('b', 2, 0, 5), slider('c', 1, -3, 3), slider('d', 3, 1, 8),
    L`y=a\sin\left(x\right)`, L`y=\cos\left(bx\right)`, L`x^{2}+y^{2}=d`,
    L`\left(c+\cos\left(t\right),\sin\left(bt\right)\right)`, L`y=\sum_{n=1}^{5}\frac{\sin\left(nx\right)}{n}+c`,
    L`r=a+\cos\left(d\theta\right)`, L`y<\sin\left(x\right)+c`) },
  ...opt.expr.map((latex, i) => ({ name: `custom ${i + 1}`, rows: rows(latex) })),
];
const pattern = opt.only && new RegExp(opt.only, 'i');
const scenarios = SCENARIOS.filter(s => !pattern || pattern.test(s.name));
const QUICK = ['zoom-in', 'zoom-out', 'pan', 'orbit', 'type'];
const gestureNames = opt.gestures ? opt.gestures.split(',') : opt.quick ? QUICK : Object.keys(GESTURES);
for (const g of gestureNames) if (!GESTURES[g]) throw new Error(`unknown gesture ${g}; known: ${Object.keys(GESTURES).join(', ')}`);

const PROFILES = {
  laptop: { width: 1440, height: 900, dpr: 2, cpu: 1 },
  '4k': { width: 2560, height: 1440, dpr: 2, cpu: 1 },
  lowend: { width: 1280, height: 800, dpr: 1, cpu: 4 },
};
const profiles = (opt.profile === 'all' ? Object.keys(PROFILES) : opt.profile.split(',')).map(name => {
  if (!PROFILES[name]) throw new Error(`unknown profile ${name}; known: ${Object.keys(PROFILES).join(', ')}, all`);
  const p = { name, ...PROFILES[name] };
  if (opt.size) [p.width, p.height] = opt.size.split('x').map(Number);
  if (opt.dpr) p.dpr = Number(opt.dpr);
  if (opt.cpu) p.cpu = Number(opt.cpu);
  return p;
});

// ---- builds and servers ----
const vite = [resolve(root, 'node_modules/vite/bin/vite.js')];
const servers = [];
const run = (cmd, args, options = {}) => {
  const r = spawnSync(cmd, args, { stdio: 'inherit', ...options });
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(' ')} failed (${r.status})`);
};
async function serve(args, cwd = root) {
  const port = 5300 + servers.length;
  const server = spawn(process.execPath, [...vite, ...args, '--port', String(port), '--strictPort', '--host', '127.0.0.1'], { cwd, stdio: 'ignore' });
  servers.push(server);
  const url = `http://127.0.0.1:${port}`;
  for (let attempt = 0; ; attempt++) {
    try { if ((await fetch(url, { signal: AbortSignal.timeout(1000) })).ok) return url; } catch {}
    if (server.exitCode != null || attempt > 160) throw new Error(`server for ${cwd} did not start`);
    await sleep(250);
  }
}
async function currentBuild() {
  if (process.env.LOCUS_URL) return process.env.LOCUS_URL;
  if (opt.dev) return serve([]);
  const out = 'target/bench-ux/dist';
  if (!opt['skip-build'] || !existsSync(`${out}/index.html`)) {
    console.log('Building the production bundle ...');
    run(process.execPath, [...vite, 'build', '--outDir', out, '--emptyOutDir', '--logLevel', 'error']);
  }
  return serve(['preview', '--outDir', out]);
}
// Builds a git ref in a temporary worktree (WASM included), cached by commit.
async function refBuild(ref) {
  const sha = spawnSync('git', ['rev-parse', '--short', ref], { encoding: 'utf8' }).stdout.trim();
  if (!sha) throw new Error(`unknown git ref ${ref}`);
  const dir = resolve(root, `target/bench-ux/ref-${sha}`), dist = `${dir}/dist`;
  if (!existsSync(`${dist}/index.html`)) {
    console.log(`Building ${ref} (${sha}) in a worktree; the first build compiles the WASM engine and takes a few minutes ...`);
    const tree = `${dir}/tree`;
    await rm(tree, { recursive: true, force: true });
    spawnSync('git', ['worktree', 'prune']);
    run('git', ['worktree', 'add', '--detach', tree, sha]);
    try {
      if (!(await readFile(`${tree}/src/main.tsx`, 'utf8')).includes('__locus'))
        throw new Error(`${ref} predates the ?perf hook in src/main.tsx, so it cannot be measured`);
      await symlink(resolve(root, 'node_modules'), `${tree}/node_modules`);
      const env = { ...process.env, CARGO_TARGET_DIR: resolve(root, 'target') };
      run('wasm-pack', ['build', 'crates/wasm', '--target', 'web', '--out-dir', '../../src/wasm', '--release', '--no-pack'], { cwd: tree, env });
      // Refs from before the editor was rewritten build its old crate.
      const editor = existsSync(`${tree}/crates/mathfield-wasm`) ? ['mathfield-wasm', 'mathfield'] : ['mathslate', 'mathslate'];
      run('wasm-pack', ['build', `crates/${editor[0]}`, '--target', 'web', '--out-dir', `../../src/${editor[1]}/pkg`, '--release', '--no-pack'], { cwd: tree, env });
      run(process.execPath, [...vite, 'build', '--outDir', dist, '--emptyOutDir', '--logLevel', 'error'], { cwd: tree });
    } finally {
      spawnSync('git', ['worktree', 'remove', '--force', tree]);
    }
  }
  return { url: await serve(['preview', '--outDir', dist]), label: `${ref} (${sha})` };
}

const commitOf = () => {
  const commit = spawnSync('git', ['rev-parse', '--short', 'HEAD'], { encoding: 'utf8' }).stdout.trim();
  const dirty = spawnSync('git', ['status', '--porcelain', '--untracked-files=no'], { encoding: 'utf8' }).stdout.trim() !== '';
  return commit + (dirty ? '-dirty' : '');
};
const targets = [{ name: 'current', label: `working tree (${commitOf()})`, url: await currentBuild() }];
if (opt.compare) {
  const other = /^https?:/.test(opt.compare) ? { url: opt.compare, label: opt.compare } : await refBuild(opt.compare);
  targets.unshift({ name: 'compare', ...other });
}

// ---- browser ----
const launch = { headless: !opt.headed, args: ['--ignore-gpu-blocklist', '--disable-renderer-backgrounding',
  '--disable-background-timer-throttling', '--disable-backgrounding-occluded-windows', '--enable-precise-memory-info'] };
let browser;
try { browser = await chromium.launch({ ...launch, ...(opt.chromium ? {} : { channel: 'chrome' }) }); }
catch { browser = await chromium.launch(launch); }
const analyzerContext = await browser.newContext();
const analyzer = await analyzerContext.newPage();
if (opt.trace) await mkdir(opt.trace, { recursive: true });

const metricsOf = async cdp => Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map(m => [m.name, m.value]));
const delta = (a, b) => Object.fromEntries(Object.keys(b).map(k => [k, b[k] - (a[k] ?? 0)]));
const slope = ys => {
  if (ys.length < 3) return null;
  const n = ys.length, mx = (n - 1) / 2, my = ys.reduce((a, b) => a + b) / n;
  let num = 0, den = 0;
  ys.forEach((y, x) => { num += (x - mx) * (y - my); den += (x - mx) ** 2; });
  return num / den;
};

/** % of the plot that changes when nothing should: settled pixels vs. after a no-op nudge. */
async function staleScreen(page, clip, shot) {
  await page.evaluate(() => window.__ux.nudge());
  const after = (await waitStable(page, analyzer, clip)).shot;
  return screenshotMismatch(analyzer, shot, after, { x: 0, y: 0, w: 1, h: 1 });
}

async function openScenario(target, profile, scenario) {
  const mode = scenario.mode ?? '2d';
  const context = await browser.newContext({ viewport: { width: profile.width, height: profile.height }, deviceScaleFactor: profile.dpr });
  await context.addInitScript(instrument);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  // Seed the document through autosave: the app's normal startup path.
  const span = scenario.span ?? 20, aspect = profile.height / Math.max(1, profile.width - 380);
  const view = { xMin: -span / 2, xMax: span / 2, yMin: -span * aspect / 2, yMax: span * aspect / 2 };
  const saved = JSON.stringify({ title: `UX: ${scenario.name}`, rows: scenario.rows, view, mode, settings: { lockAspect: true } });
  await page.addInitScript(s => { try { localStorage.setItem('locus:autosave:v1', s); } catch {} }, saved);
  const cdp = await context.newCDPSession(page);
  await cdp.send('Performance.enable');
  if (profile.cpu > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: profile.cpu });
  await page.goto(`${target.url}/?perf${opt.query ? '&' + opt.query : ''}`);
  await page.waitForFunction(() => window.__locus && window.__ux, null, { timeout: 60000 });
  const startup = await page.evaluate(t => window.__ux.waitSettled(t), 30000);
  const box = await page.locator('[data-plot]').boundingBox();
  // Navigation start -> the plot's pixels stop changing (includes shader compiles and fallbacks).
  // A shader still compiling shows the CPU preview for a while; judge the picture only once it is done, so
  // a missed repaint after the compile still shows up as stale but a slow compile does not.
  await page.waitForFunction(() => !window.__ux.compiling(), null, { timeout: 30000 }).catch(() => {});
  const { stableAt: startupVisual, shot: startShot } = await waitStable(page, analyzer, box, { interval: 100 });
  const startupStalePct = await staleScreen(page, box, startShot);
  const vsync = await page.evaluate(() => window.__ux.vsync());
  const rowErrors = await page.evaluate(() => window.__ux.rowErrors());
  const fixture = await page.evaluate(() => { const g = window.__locus.useGraph.getState(); return { rows: g.rows, view: g.view, camera: g.camera, mode: g.mode }; });
  const gpu = await page.evaluate(() => window.__ux.gpu());
  return { target, profile, scenario, context, page, cdp, errors, startup, startupVisual, startupStalePct, vsync, rowErrors, fixture, gpu, heap: [] };
}

async function reset(s) {
  const { page, profile, fixture, cdp } = s;
  // Only the front page renders at full priority; with several open (A/B, fresh
  // renders) a background page measures slower on identical code.
  await page.bringToFront();
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: profile.width, height: profile.height });
  await page.evaluate(f => {
    document.activeElement?.blur?.();
    window.__locus.useGraph.setState({ ...f, selection: [], focus: null, active: null, past: [], future: [], lastEdit: null });
  }, fixture);
  await page.evaluate(t => window.__ux.waitSettled(t), settleTimeout);
  await sleep(250);
  await cdp.send('HeapProfiler.collectGarbage').catch(() => {});
  s.heap.push((await metricsOf(cdp)).JSHeapUsedSize);
}

async function measure(s, gesture, { visualRun, detailedTrace }) {
  const { page, cdp, scenario, vsync, profile } = s;
  const spec = GESTURES[gesture];
  await reset(s);
  if (spec.setup) { await spec.setup(page, scenario); await page.evaluate(t => window.__ux.waitSettled(t), settleTimeout); await sleep(200); }
  const stopTrace = await startTrace(cdp, detailedTrace);
  const stopCast = visualRun ? await startScreencast(cdp, profile.width) : null;
  if (stopCast) await sleep(300);
  const perf0 = await metricsOf(cdp), wall0 = performance.now();
  await page.evaluate(() => window.__ux.start());
  try { await spec.run(page, scenario, profile); }
  catch (error) {
    await page.evaluate(() => window.__ux.stop());
    await stopCast?.(); await stopTrace();
    throw error;
  }
  await page.evaluate(() => window.__ux.mark('gestureEnd'));
  const settledAt = await page.evaluate(t => window.__ux.waitSettled(t), settleTimeout);
  const unsettled = settledAt == null ? await page.evaluate(() => window.__ux.unsettled()) : null;
  const perf = { ...delta(perf0, await metricsOf(cdp)), wallMs: performance.now() - wall0 };
  // Idle: after a grace period for debounced follow-up work (key points, labels).
  await sleep(400);
  // Progressive refinement of a frame too costly for one GPU frame keeps drawing for a while after the
  // gesture. That tail is bounded work (covered by "screen settle"); idle means what never stops, so
  // start the window once drawing has paused for 300 ms, giving up after 3 s (a loop then fails the row).
  await page.evaluate(() => new Promise(done => { const t0 = performance.now(); const poll = () => (performance.now() - (window.__ux.lastDraw ?? 0) > 300 || performance.now() - t0 > 3000 ? done() : setTimeout(poll, 50)); poll(); }));
  const idleStart = await page.evaluate(() => performance.now());
  await sleep(idleMs);
  const idleEnd = await page.evaluate(() => performance.now());
  await sleep(100); // let the last GPU timer queries resolve
  const raw = await page.evaluate(() => window.__ux.stop());
  const cast = stopCast ? await stopCast() : null;
  const events = await stopTrace();
  if (detailedTrace) await writeFile(`${opt.trace}/${[profile.name, s.target.name, scenario.name, gesture].join('-').replace(/\W+/g, '-')}.json`, traceFile(events));
  const trace = parseTrace(events.sort((a, b) => a.ts - b.ts), raw.marks.start);
  const m = analyze({ raw, trace, perf, settledAt, vsync, gesture, kind: spec.kind, idle: [idleStart, idleEnd] });
  m.unsettled = unsettled;
  if (!cast) return m;

  // ---- what the screen showed ----
  const inputs = raw.inputs.map(i => i.t);
  const first = inputs.length ? Math.min(...inputs) : raw.t0, last = Math.max(inputs.length ? Math.max(...inputs) : raw.t0, raw.marks.gestureEnd);
  const box = await page.locator('[data-plot]').boundingBox();
  const vp = page.viewportSize();
  const crop = { x: box.x / vp.width, y: box.y / vp.height, w: box.width / vp.width, h: box.height / vp.height };
  const lums = await decode(analyzer, cast.frames, crop);
  const frames = cast.frames.map((f, i) => ({ t: f.t - raw.timeOrigin, lum: lums[i] })).sort((a, b) => a.t - b.t);
  const vis = visualMetrics(frames, first, last, cast.end - raw.timeOrigin);
  // Does the settled picture match what a fresh load of the same state draws?
  await sleep(700); // autosave writes 500 ms after the last change
  // A fresh load has nothing focused or selected; a focused row shows its key points,
  // so compare the graph under the same interaction state.
  await page.evaluate(() => { document.activeElement?.blur?.(); window.__locus.useGraph.setState({ selection: [], active: null }); });
  const clip = { x: box.x, y: box.y, width: box.width, height: box.height };
  const before = (await waitStable(page, analyzer, clip)).shot;
  vis.stalePct = await staleScreen(page, clip, before);
  // The fresh tab shares this origin's storage, and its own autosave would bump the revision, so this
  // tab's later saves would be refused as a conflict with "another tab"; put the snapshot back afterwards.
  const savedDoc = await page.evaluate(() => localStorage.getItem('locus:autosave:v1'));
  const fresh = await s.context.newPage();
  try {
    await fresh.setViewportSize(vp);
    await fresh.goto(`${s.target.url}/?perf${opt.query ? '&' + opt.query : ''}`);
    await fresh.waitForFunction(() => window.__locus && window.__ux, null, { timeout: 60000 });
    if (await fresh.evaluate(t => window.__ux.waitSettled(t), settleTimeout) != null) {
      const { shot: loaded, stableAt } = await waitStable(fresh, analyzer, clip);
      vis.freshStableMs = round(stableAt);
      // Repaint the fresh page too, so a missed repaint on load is not blamed on the gesture.
      await fresh.evaluate(() => window.__ux.nudge());
      const after = (await waitStable(fresh, analyzer, clip)).shot;
      vis.freshLoadStalePct = await screenshotMismatch(analyzer, loaded, after, { x: 0, y: 0, w: 1, h: 1 });
      vis.freshMismatchPct = await screenshotMismatch(analyzer, before, after, { x: 0, y: 0, w: 1, h: 1 });
      if (vis.freshMismatchPct > 0.5) {
        const dir = resolve(dirname(opt.out), 'mismatch'), name = [profile.name, s.target.name, scenario.name, gesture].join('-').replace(/\W+/g, '-');
        await mkdir(dir, { recursive: true });
        await writeFile(`${dir}/${name}-settled.png`, Buffer.from(before, 'base64'));
        await writeFile(`${dir}/${name}-fresh.png`, Buffer.from(after, 'base64'));
        vis.mismatchImages = `${dir}/${name}-{settled,fresh}.png`;
      }
    }
  } finally {
    await fresh.close();
    await page.evaluate(d => { try { d == null ? localStorage.removeItem('locus:autosave:v1') : localStorage.setItem('locus:autosave:v1', d); } catch {} }, savedDoc);
    await page.bringToFront();
  }
  return { visual: vis };
}

// ---- main loop ----
const results = [], comparisons = [], memory = [], startups = [];
let meta = null;
const order = run => run % 2 ? [...targets].reverse() : targets;
try {
  // Warm HTTP and compiled-code caches so the first scenario's startup is comparable.
  for (const t of targets) { const p = await browser.newPage(); await p.goto(`${t.url}/?perf${opt.query ? '&' + opt.query : ''}`); await p.waitForFunction(() => window.__locus, null, { timeout: 60000 }); await sleep(800); await p.close(); }
  for (const profile of profiles) {
    console.log(`\n=== ${profile.name}: ${profile.width}x${profile.height} @${profile.dpr}x, CPU x${profile.cpu}${targets.length > 1 ? `, ${targets.map(t => t.label).join(' vs ')}` : ''} ===`);
    for (const scenario of scenarios) {
      const mode = scenario.mode ?? '2d';
      // Exactly one benchmark page is alive at a time. With two open, whichever
      // was opened second measured far faster on identical code, so A/B runs
      // open a fresh page per measurement instead of keeping one per build.
      const ab = targets.length > 1;
      let live = null;
      const errors = new Map(targets.map(t => [t, []])), heaps = new Map(targets.map(t => [t, []]));
      const close = async () => { if (live) { errors.get(live.target).push(...live.errors); await live.context.close(); live = null; } };
      const session = async target => {
        if (live?.target === target && !ab) return live;
        await close();
        live = await openScenario(target, profile, scenario);
        live.heap = heaps.get(target);
        return live;
      };
      const ms = x => x == null ? 'timed out' : `${round(x)} ms`;
      const opened = [];
      for (const t of targets) {
        const s = await session(t);
        opened.push({ target: t, startup: s.startup, startupVisual: s.startupVisual, startupStalePct: s.startupStalePct, rowErrors: s.rowErrors, vsync: s.vsync });
        meta ??= { ...s.gpu, browser: browser.version(), vsync: round(s.vsync, 2) };
      }
      const vsyncOf = new Map(opened.map(o => [o.target, o.vsync]));
      console.log(`\n${scenario.name}  startup: state final ${opened.map(o => ms(o.startup)).join(' / ')}, pixels final ${opened.map(o => ms(o.startupVisual)).join(' / ')}`
        + opened.map(o => o.startupStalePct > 0.5 ? `  ✗ stale screen after load (${o.target.name}): a no-op redraw changed ${o.startupStalePct}% of the plot` : '').join(''));
      for (const o of opened) {
        startups.push({ profile: profile.name, target: o.target.name, scenario: scenario.name, stateMs: round(o.startup), pixelsMs: round(o.startupVisual), stalePct: o.startupStalePct });
        if (o.rowErrors.length) console.warn(`  ! rows report errors (${o.target.name}), so this scenario may not measure what it claims: ${o.rowErrors.join('; ')}`);
      }
      for (const gesture of gestureNames) {
        const spec = GESTURES[gesture];
        if (!spec.modes.includes(mode) || (spec.needsSlider && !scenario.rows.some(r => r.slider))
          || (spec.needsTyped && !scenario.typed) || (spec.minRows && scenario.rows.length < spec.minRows)) continue;
        const measured = new Map(targets.map(t => [t, { runs: [], visual: null }]));
        let failed = null;
        for (let r = 0; r < runs + (visual ? 1 : 0) && !failed; r++) {
          for (const t of order(r)) {
            const visualRun = r === runs;
            try {
              const m = await measure(await session(t), gesture, { visualRun, detailedTrace: !!opt.trace && r === 0 });
              if (visualRun) measured.get(t).visual = m.visual; else measured.get(t).runs.push(m);
            } catch (error) { failed = String(error).split('\n')[0]; break; }
          }
        }
        if (failed) { console.warn(`  ! ${gesture}: ${failed}`); continue; }
        for (const t of targets) {
          const { runs: list, visual: vis } = measured.get(t);
          const { metrics, spread } = combine(list);
          if (vis) metrics.visual = vis;
          const v = verdicts(metrics, spec.kind);
          const result = { profile: profile.name, target: t.name, scenario: scenario.name, gesture, kind: spec.kind,
            metrics, spread, unstable: unstable(metrics, spread), verdicts: v, overall: overall(v), diagnosis: diagnose(metrics, v, vsyncOf.get(t)), runs: list };
          results.push(result);
          if (ab) process.stdout.write(`  [${t.name}]`);
          printRow(result, vsyncOf.get(t), opt.verbose);
        }
        if (ab) {
          const [a, b] = targets.map(t => measured.get(t).runs);
          const rows = compareRuns(a, b);
          comparisons.push({ profile: profile.name, scenario: scenario.name, gesture, rows });
          printComparison(`${gesture}: ${targets[0].label} → ${targets[1].label}`, rows);
        }
      }
      await close();
      for (const t of targets) {
        // One page across gestures (single build only); skip warm-up samples. A steady climb is a leak.
        // Bounded caches (scenes, shaders, JIT code) fill during the first gestures; a leak
        // keeps growing after that, so judge the slope over the later half only.
        const heap = heaps.get(t), growth = !ab && heap.length >= 8 ? slope(heap.slice(Math.floor(heap.length / 2))) : null;
        memory.push({ profile: profile.name, target: t.name, scenario: scenario.name, heapMB: round(heap.at(-1) / 1e6, 1), growthKBPerGesture: round(growth / 1e3) });
        if (process.env.HEAPSERIES) console.log('HEAP', heap.map(v => Math.round(v / 1e6)).join(' '));
        if (growth > 250e3) console.log(`  ! heap grows ${round(growth / 1e3)} KB per gesture (${heap.length} samples, now ${round(heap.at(-1) / 1e6, 1)} MB)`);
        const errs = errors.get(t);
        if (errs.length) console.warn(`  ! page errors (${t.name}): ${[...new Set(errs)].slice(0, 3).join('; ')}`);
      }
    }
  }
} finally {
  await browser.close();
  for (const s of servers) s.kill();
}

// ---- summary ----
const report = { date: new Date().toISOString(), commit: commitOf(), build: opt.dev ? 'dev' : 'production', targets: targets.map(t => t.label),
  runs, visual, profiles, ...meta, budgets: (await import('./analyze.mjs')).BUDGETS, results, comparisons, memory, startups };
await mkdir(dirname(opt.out), { recursive: true });
await writeFile(opt.out, JSON.stringify(report, null, 2));
const tally = l => results.filter(r => r.target === 'current' && r.overall === l).length;
console.log(`\n${meta?.renderer ?? ''}  vsync ${meta?.vsync} ms  ${report.build}  ${runs} runs${visual ? ' + visual pass' : ''}`);
console.log(`${tally('good')} good, ${tally('ok')} needs work, ${tally('poor')} poor  →  ${opt.out}`);
if (meta && /swiftshader|llvmpipe|software/i.test(meta.renderer)) console.warn('! Software rendering: GPU numbers do not reflect real hardware.');
if (meta && !meta.timerQuery) console.warn('! EXT_disjoint_timer_query_webgl2 unavailable: GPU time not measured.');

if (opt.baseline) {
  const base = JSON.parse(await readFile(opt.baseline, 'utf8'));
  console.log(`\nAgainst ${opt.baseline} (${base.commit}), 95% bootstrap CIs over runs:`);
  let any = false;
  for (const r of results.filter(r => r.target === 'current')) {
    const b = base.results.find(x => x.profile === r.profile && x.scenario === r.scenario && x.gesture === r.gesture && x.target === 'current');
    if (!b) continue;
    const rows = compareRuns(b.runs, r.runs);
    if (rows.length) { any = true; printComparison(`${r.profile}/${r.scenario}/${r.gesture}`, rows); }
  }
  if (!any) console.log('  no changes beyond noise');
}
if (opt.strict && results.some(r => r.target === 'current' && r.overall === 'poor')) process.exitCode = 1;
