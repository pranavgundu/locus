// Logarithmic axes in the app: the settings checkboxes convert the view, curves come back in
// log coordinates, the axes are labelled in powers of ten, readouts, typed bounds and dragged
// points use real values, and undo returns to linear axes. Run with a Vite server via
// LOCUS_URL, or let this script start its own on 5199.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5199';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5199', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const errors = [], failures = [];
let checks = 0, page;

const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push({ name, error: String(error) }); console.error(`FAIL ${name}: ${error}`); }
};
const state = () => page.evaluate(() => {
  const { settings, view, rows } = window.__audit.useGraph.getState();
  return { settings, view, rows };
});
/** The settled scene's vertices for a row, once a scene for the current log settings has landed. */
const vertices = id => page.waitForFunction(({ id }) => {
  const { useScene, useGraph } = window.__audit;
  const r = useScene.getState(), s = useGraph.getState().settings;
  if (r.busy || !r.result) return null;
  const g = r.result.rows.get(id)?.graph;
  if (!g) return null;
  const v = [...g.segments, ...g.contours].flat().map(p => [p.x, p.y]);
  return v.length > 10 ? { v, log: [!!s.xLog, !!s.yLog] } : null;
}, { id }, { timeout: 20_000 }).then(h => h.jsonValue());
/** Where a view coordinate is on the page. */
const screen = (x, y) => page.evaluate(({ x, y }) => {
  const { view } = window.__audit.useGraph.getState();
  const r = document.querySelector('[data-plot] [role=application]').getBoundingClientRect();
  return { x: r.left + (x - view.xMin) / (view.xMax - view.xMin) * r.width, y: r.top + (view.yMax - y) / (view.yMax - view.yMin) * r.height };
}, { x, y });
const openSettings = async () => {
  if (await page.getByRole('checkbox', { name: 'Log x-axis' }).isVisible().catch(() => false)) return;
  await page.getByRole('button', { name: 'Graph settings' }).click();
  await page.getByRole('checkbox', { name: 'Log x-axis' }).waitFor();
};

try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(String(error)));
  // Every label the grid canvas writes, to read the axis numbers.
  await page.addInitScript(() => {
    window.__texts = new Set();
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (text, ...rest) { window.__texts.add(String(text)); return fill.call(this, text, ...rest); };
  });
  await page.goto(url, { timeout: 60_000 });
  await page.waitForSelector('[data-math-editor]');
  await page.evaluate(async () => {
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
    const [{ useGraph }, model, { useScene }] = await Promise.all([import(loaded('/src/state/store.ts')), import(loaded('/src/state/model.ts')), import(loaded('/src/engine/scene.ts'))]);
    window.__audit = { useGraph, model, useScene };
    useGraph.setState({ title: 'Log axes', mode: '2d', settings: { ...model.DEFAULT_SETTINGS, lockAspect: false },
      view: { xMin: -10, xMax: 10, yMin: -10, yMax: 1000 },
      rows: [model.expression('y=x^{2}', 'oxblood', { id: 'curve' }), model.expression('\\left(10,100\\right)', 'blue', { id: 'point' })],
      selection: [], focus: null, active: null, past: [], future: [], lastEdit: null });
  });
  await vertices('curve');

  await check('the checkboxes switch both axes to log and convert the view', async () => {
    await openSettings();
    await page.getByRole('checkbox', { name: 'Log x-axis' }).check();
    await page.getByRole('checkbox', { name: 'Log y-axis' }).check();
    const { settings, view } = await state();
    assert.equal(settings.xLog, true);
    assert.equal(settings.yLog, true);
    // x up to 10 and y up to 1000: one and three decades.
    assert.ok(Math.abs(view.xMax - 1) < 1e-9 && Math.abs(view.yMax - 3) < 1e-9, JSON.stringify(view));
    assert.ok(view.xMin < view.xMax - 0.9 && view.yMin < view.yMax - 0.9, JSON.stringify(view));
  });

  await check('y = x² is a straight line of slope 2 on log-log axes', async () => {
    let got;
    for (let i = 0; i < 40; i++) {
      got = await vertices('curve');
      if (got.log[0] && got.log[1] && got.v.every(([u, v]) => Math.abs(v - 2 * u) < 1e-6)) break;
      await page.waitForTimeout(100);
    }
    const bad = got.v.find(([u, v]) => Math.abs(v - 2 * u) > 1e-6);
    assert.equal(bad, undefined, `vertex ${bad} is off v = 2u`);
  });

  await check('the axes are numbered in powers of ten', async () => {
    await page.keyboard.press('Escape');
    await page.evaluate(() => window.__texts.clear());
    await page.evaluate(() => { const g = window.__audit.useGraph.getState(); g.setView({ ...g.view, xMin: -3, xMax: 1, yMin: -6, yMax: 7 }); });
    await page.waitForFunction(() => ['0.01', '0.02', '0.05', '0.1', '1', '100', '10⁶'].every(t => window.__texts.has(t)), null, { timeout: 5000 })
      .catch(async () => { throw new Error(`labels: ${[...await page.evaluate(() => [...window.__texts])]}`); });
    const texts = await page.evaluate(() => [...window.__texts]);
    assert.ok(!texts.some(t => t.startsWith('−')), `a negative label on a log axis: ${texts}`);
  });

  await check('hovering the curve reads real coordinates', async () => {
    // u = 0.5 is x = √10 ≈ 3.1623, where y = 10.
    await vertices('curve');
    const label = page.getByText(/^\(3\.16\d*, 10(\.0+)?\)$/);
    for (let attempt = 0; ; attempt++) {
      const at = await screen(0.5, 1);
      await page.mouse.move(at.x - 30, at.y - 30);
      await page.mouse.move(at.x, at.y, { steps: 4 });
      try { await label.waitFor({ timeout: 1500 }); break; }
      catch (error) { if (attempt >= 4) throw error; }
    }
  });

  await check('typed bounds show and take real values', async () => {
    await openSettings();
    const xMax = page.getByLabel('xMax', { exact: true });
    assert.equal((await xMax.inputValue()).replace('−', '-'), '10');
    await xMax.fill('100');
    await xMax.press('Enter');
    await page.waitForFunction(() => Math.abs(window.__audit.useGraph.getState().view.xMax - 2) < 1e-9);
    await page.keyboard.press('Escape');
  });

  await check('dragging a point writes real values', async () => {
    await page.evaluate(() => { const g = window.__audit.useGraph.getState(); g.setView({ xMin: -1, xMax: 3, yMin: -1, yMax: 4 }); });
    await page.waitForTimeout(300);
    const from = await screen(1, 2), to = await screen(1.5, 2.5);
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps: 6 });
    await page.mouse.up();
    const latex = (await state()).rows.find(r => r.id === 'point').latex;
    const [x, y] = /\\left\(([^,]+),([^)]+)\\right\)/.exec(latex).slice(1).map(Number);
    assert.ok(Math.abs(Math.log10(x) - 1.5) < 0.02 && Math.abs(Math.log10(y) - 2.5) < 0.02, latex);
  });

  await check('undo returns to linear axes and the old view', async () => {
    // Undo the drag, the bound and the y and x switches.
    for (let i = 0; i < 6; i++) await page.evaluate(() => window.__audit.useGraph.getState().undo());
    const { settings, view } = await state();
    assert.ok(!settings.xLog && !settings.yLog, JSON.stringify(settings));
    assert.deepEqual(view, { xMin: -10, xMax: 10, yMin: -10, yMax: 1000 });
    const got = await vertices('curve');
    assert.ok(got.v.some(([x, y]) => Math.abs(x - 5) < 0.2 && Math.abs(y - x * x) < 1e-6), 'y = x² is back in linear coordinates');
  });

  await check('no page errors', async () => assert.deepEqual(errors, []));
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) {
  console.error(`\n${failures.length} log-axis check(s) failed`);
  process.exit(1);
}
console.log(`\nAll ${checks} log-axis checks passed.`);
