// What the GPU path does while a slider moves, and what the app says about graphs that stay on the CPU.
// Needs a real GPU (Chrome, not the headless SwiftShader Chromium, which keeps expression shaders off),
// and a running Vite server: LOCUS_URL=http://localhost:1420 node scripts/bench/gpu.mjs
//
// For each graph: 20 slider steps, counting driver shader compiles and links (should be 0: the slider's
// value is a uniform), and the step time. Then the "CPU" tag on a row declined by the GPU, with its reason.
import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://localhost:1420';
const cases = [
  ['implicit curve', ['\\sin\\left(ax\\right)+\\sin\\left(y\\right)=\\sin\\left(xy\\right)'], 'expression'],
  ['implicit, restricted by a slider', ['\\sin\\left(x\\right)+\\sin\\left(y\\right)=\\sin\\left(xy\\right)\\left\\{x<a\\right\\}'], 'expression'],
  ['inequality fill (<=)', ['y\\le a\\sin\\left(x\\right)'], 'fill'],
  ['inequality fill (strict <)', ['y<a\\sin\\left(x\\right)'], null],
];
let browser;
try { browser = await chromium.launch({ channel: 'chrome', args: ['--ignore-gpu-blocklist'] }); }
catch { console.error('Chrome is not installed; the SwiftShader Chromium keeps expression shaders off.'); process.exit(2); }
let failures = 0;
for (const [name, rows, kind] of cases) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await context.addInitScript(() => {
    window.__gl = { compile: 0, link: 0 };
    const c = WebGL2RenderingContext.prototype.compileShader, l = WebGL2RenderingContext.prototype.linkProgram;
    WebGL2RenderingContext.prototype.compileShader = function (s) { window.__gl.compile++; return c.call(this, s); };
    WebGL2RenderingContext.prototype.linkProgram = function (p) { window.__gl.link++; return l.call(this, p); };
  });
  const page = await context.newPage();
  await page.goto(`${url}/?perf`);
  await page.waitForFunction(() => window.__locus);
  await page.evaluate(async (rows) => {
    const loaded = n => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === n) || n;
    const model = await import(loaded('/src/state/model.ts'));
    const slider = { ...model.expression('a=2', 'ink'), slider: { min: 0, max: 10, step: 0 } };
    window.__locus.useGraph.getState().commit(() => ({ title: 't', rows: [slider, ...rows.map(r => model.expression(r, 'prussian'))] }));
  }, rows);
  const settle = () => page.waitForFunction(() => { const s = window.__locus.useScene.getState(); return s.result && !s.busy; });
  await settle(); await page.waitForTimeout(600);
  const before = await page.evaluate(() => ({ ...window.__gl }));
  const id = await page.evaluate(() => window.__locus.useGraph.getState().rows[0].id);
  const t = Date.now();
  for (let i = 1; i <= 20; i++) {
    await page.evaluate(([id, v]) => window.__locus.useGraph.getState().updateRow(id, { latex: `a=${v}` }), [id, 2 + i * 0.13]);
    await settle();
  }
  await page.waitForTimeout(300);
  const after = await page.evaluate(() => ({ ...window.__gl }));
  const drawn = await page.evaluate(() => [...window.__locus.useScene.getState().result.rows.values()].filter(r => r.graph).map(r => r.graph.implicit_shader?.kind ?? null));
  const tag = await page.locator('[data-cpu-note]').count() ? await page.locator('[data-cpu-note]').first().getAttribute('title') : null;
  const compiles = after.compile - before.compile;
  const ok = drawn.includes(kind) && compiles === 0 && (kind ? tag === null : /strict inequality/.test(tag ?? ''));
  if (!ok) failures++;
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name.padEnd(34)} +${compiles} compiles, +${after.link - before.link} links, ${((Date.now() - t) / 20).toFixed(0)} ms/step  [${drawn.join(', ') || 'CPU geometry'}]${tag ? `  tag: ${tag}` : ''}`);
  await context.close();
}
await browser.close();
assert.equal(failures, 0, `${failures} GPU check(s) failed`);
