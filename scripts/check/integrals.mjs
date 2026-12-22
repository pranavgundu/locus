/** Full-app typing → editor → worker/WASM → scene → canvas regression checks. */
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const port = 5198;
const url = process.env.LOCUS_URL || `http://127.0.0.1:${port}`;
const server = process.env.LOCUS_URL ? null : spawn(process.execPath,
  ['node_modules/vite/bin/vite.js', '--port', String(port), '--strictPort', '--host', '127.0.0.1'],
  { stdio: 'ignore' });
let browser;
try {
  for (let attempt = 0; ; attempt++) {
    try { if ((await fetch(url)).ok) break; } catch {}
    if (attempt > 150) throw new Error('Vite did not start');
    await new Promise(resolve => setTimeout(resolve, 200));
  }
  browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  const errors = [];
  page.on('pageerror', error => errors.push(String(error)));
  page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
  await page.goto(url, { timeout: 120000 });
  await page.waitForSelector('[data-plot] canvas');
  await page.evaluate(async () => {
    const loaded = path => performance.getEntriesByType('resource').map(e => e.name)
      .find(url => new URL(url).pathname === path) || path;
    window.__integralStore = (await import(loaded('/src/state/store.ts'))).useGraph;
    window.__integralScene = (await import(loaded('/src/engine/scene.ts'))).useScene;
    window.__integralExpression = (await import(loaded('/src/state/model.ts'))).expression;
  });
  let id;
  const fresh = async () => {
    id = `integral-${Math.random().toString(36).slice(2)}`;
    await page.evaluate(id => {
      const store = window.__integralStore;
      store.getState().load({ title: 'Integral checks', settings: store.getState().settings,
        rows: [window.__integralExpression('', 'oxblood', { id })],
        view: { xMin: -3, xMax: 3, yMin: -3, yMax: 3 } });
      store.setState({ keypad: true });
    }, id);
    await page.locator('[data-math-editor] .math-field').click();
  };
  const type = text => page.keyboard.type(text, { delay: 10 });
  const settled = async (family = true) => {
    await page.waitForFunction(({ id, family }) => {
      const { result, busy, failure } = window.__integralScene.getState();
      const input = window.__integralStore.getState().rows.find(r => r.id === id);
      const source = result?.doc.expressions.find(r => r.id === id)?.source;
      const row = result?.rows.get(id);
      return !busy && !failure && input?.latex && source === input.latex && row
        && (family ? !row.error && row.graph?.segments.length >= 5 : !!row.error);
    }, { id, family }, { timeout: 60000 });
    return page.evaluate(id => window.__integralScene.getState().result.rows.get(id), id);
  };
  const family = async name => {
    const row = await settled();
    assert.equal(row.error, null, name);
    assert.deepEqual(row.missing, [], name);
    assert.equal(row.graph.segments.length, 5, name);
    assert.ok(row.graph.field_segments.length > 0, `${name}: slope field`);
    for (const segment of row.graph.segments) {
      assert.ok(segment.length > 10, `${name}: sampled curve`);
      assert.ok(segment.every(p => Number.isFinite(p.x) && Number.isFinite(p.y)), name);
    }
    // Check the composited plot, not just geometry or a nonempty grid canvas.
    const png = await page.locator('[data-plot]').screenshot();
    const ink = await page.evaluate(async base64 => {
      const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
      const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
      const canvas = new OffscreenCanvas(image.width, image.height);
      const ctx = canvas.getContext('2d');
      ctx.drawImage(image, 0, 0);
      const { data } = ctx.getImageData(0, 0, image.width, image.height);
      // The theme's own red, so a change of theme cannot make this pass or fail by itself.
      const [r, g, b] = getComputedStyle(document.documentElement).getPropertyValue('--ink-oxblood').trim()
        .match(/^#(..)(..)(..)$/).slice(1).map(h => parseInt(h, 16));
      let red = 0;
      for (let i = 0; i < data.length; i += 4) {
        if (Math.abs(data[i] - r) < 16 && Math.abs(data[i + 1] - g) < 16 && Math.abs(data[i + 2] - b) < 16) red++;
      }
      image.close();
      return red;
    }, png.toString('base64'));
    assert.ok(ink > 100, `${name}: oxblood curves must actually render (${ink} pixels)`);
    console.log(`PASS: ${name}`);
    return row;
  };

  for (const text of ['antiderivative(x^2,x)', 'indefinite_integral(x^2,x)',
    'antiderivative(sin(x),x)', 'antiderivative(q^2,q)', 'antiderivative(e^(-x^2),x)']) {
    await fresh();
    await type(text);
    await family(`typed ${text}`);
  }

  await fresh();
  await type('int');
  await page.keyboard.press('Tab'); // lower → upper bound
  await page.keyboard.press('Tab'); // upper bound → integrand
  await type('x^2');
  await page.keyboard.press('Tab'); // leave exponent
  await type(' dx');
  await family('typed ∫ with empty bounds and dx');

  await fresh();
  await page.getByRole('button', { name: 'functions', exact: true }).click();
  await page.getByRole('button', { name: '∫ f dx', exact: true }).click();
  await type('x^2');
  await page.keyboard.press('Tab');
  await type(' dx');
  await family('keypad indefinite integral → typed integrand → graph');

  // Editing, undo/redo, and recovery from an incomplete differential.
  await page.keyboard.press('Backspace');
  const incomplete = await settled(false);
  assert.match(incomplete.error, /differential/);
  // Start a distinct undo step instead of coalescing deletion and repair.
  await page.waitForTimeout(650);
  await type('x');
  await family('finishing an incomplete differential recovers');
  await page.keyboard.press('Control+z');
  await settled(false);
  await page.keyboard.press('Control+Shift+z');
  await family('redo restores the integral');

  const before = await settled();
  await page.evaluate(() => window.__integralStore.getState().setView({ xMin: 2, xMax: 6, yMin: -3, yMax: 12 }));
  await page.waitForFunction(() => {
    const { busy, result } = window.__integralScene.getState();
    return !busy && result?.bounds.x_min > 0;
  });
  const after = await settled();
  const residuals = graph => graph.segments[2].map(p => p.y - p.x ** 3 / 3);
  for (const graph of [before.graph, after.graph]) {
    assert.ok(residuals(graph).every(c => Math.abs(c) < 1e-8), 'pan must not change the integration constant');
  }
  console.log('PASS: panning preserves the family');
  assert.deepEqual(errors, []);
  if (process.env.LOCUS_SCREENSHOT) await page.screenshot({ path: process.env.LOCUS_SCREENSHOT, fullPage: true });
  console.log('Indefinite-integral full-app checks passed.');
} finally {
  await browser?.close();
  server?.kill();
}
