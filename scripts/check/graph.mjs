// Run against `bun run dev`: LOCUS_URL=http://127.0.0.1:1420 node scripts/check/graph.mjs
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
const browser = await chromium.launch({ headless: true });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
const errors = [];
page.on('pageerror', error => errors.push(String(error)));
try {
  await page.goto(process.env.LOCUS_URL || 'http://127.0.0.1:1420');
  await page.waitForSelector('[data-plot] canvas');
  await page.evaluate(async () => {
    // Match the app's versioned module URLs when running against a Vite HMR server.
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(url => new URL(url).pathname === name) || name;
    window.__locusGraph = await import(loaded('/src/state/store.ts'));
    window.__locusScene = await import(loaded('/src/engine/scene.ts'));
    const { useGraph } = window.__locusGraph;
    useGraph.getState().load({ title: 'UI checks', settings: useGraph.getState().settings, rows: [{
      id: 'table-check', kind: 'table', columns: [
        { id: 'x', latex: 'x_1', values: ['', ''], color: 'ink', hidden: true },
        { id: 'y', latex: 'y_1', values: ['', ''], color: 'oxblood', hidden: false },
      ],
    }] });
  });
  const first = page.locator('[data-cell="0:0"]');
  await first.focus();
  await first.evaluate(el => {
    const clipboardData = new DataTransfer();
    clipboardData.setData('text/plain', '0\t1\n1\t3\n2\t5\n3\t7\n');
    el.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
  });
  await page.waitForFunction(() => document.querySelector('[data-cell="1:3"]')?.dataset.value === '7');
  // There are no preset fits: Add regression puts `y_1 ~` below the table with the caret after it.
  assert.equal(await page.getByText('fit', { exact: true }).count(), 0);
  await page.getByRole('button', { name: 'Add regression', exact: true }).click();
  await page.waitForFunction(() => document.activeElement?.closest('[data-math-editor]')?.getAttribute('data-latex')?.replace(/[\s{}]/g, '') === 'y_1\\sim');
  await page.keyboard.type('mx1+b');
  await page.getByLabel('Regression results').waitFor();
  assert.match(await page.getByLabel('Regression results').innerText(), /4 observations/);
  const slope = () => page.evaluate(async () => {
    const { useScene } = window.__locusScene;
    return [...useScene.getState().result.rows.values()].find(r => r.regression)?.regression?.parameters.find(p => p.name === 'm')?.value;
  });
  // The panel is already up for `y_1 ~ m x_1`: wait for the fit of the finished formula.
  await page.waitForFunction(() => [...window.__locusScene.useScene.getState().result.rows.values()].some(r => r.regression?.parameters.length === 2));
  assert.ok(Math.abs(await slope() - 2) < 1e-6, `slope ${await slope()}`);
  // Editing one cell recomputes the live fit.
  await page.locator('[data-cell="1:3"]').click();
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+a' : 'Control+a');
  await page.keyboard.type('9');
  await page.waitForFunction(async () => {
    const { useScene } = window.__locusScene;
    const fit = [...useScene.getState().result.rows.values()].find(r => r.regression)?.regression;
    return fit && Math.abs(fit.parameters.find(p => p.name === 'm')?.value - 2.6) < 1e-5;
  });
  // Tab/Shift-Tab wrap across rows; Enter extends an empty last row.
  await page.locator('[data-cell="1:3"]').focus();
  await page.keyboard.press('Tab');
  await page.waitForFunction(() => document.activeElement?.closest('[data-cell]')?.getAttribute('data-cell') === '0:4');
  await page.keyboard.press('Shift+Tab');
  await page.waitForFunction(() => document.activeElement?.closest('[data-cell]')?.getAttribute('data-cell') === '1:3');
  await page.locator('[data-cell="0:4"]').focus();
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.activeElement?.closest('[data-cell]')?.getAttribute('data-cell') === '0:5');

  const checks = [];
  for (const mode of ['2d', '3d']) {
    await page.evaluate(async mode => {
      const { useGraph } = window.__locusGraph;
      const { expression } = await import('/src/state/model.ts');
      useGraph.setState({ mode, rows: [expression(mode === '2d' ? 'y=x^2' : 'z=\\sin(x)+\\cos(y)', 'oxblood')] });
    }, mode);
    await page.waitForFunction(async mode => {
      const { useScene } = window.__locusScene;
      return useScene.getState().result?.mode === mode && !useScene.getState().busy;
    }, mode);
    // The 3D renderer is a lazily loaded chunk (src/graph/Lazy.tsx): its canvas can arrive after the scene.
    await page.waitForSelector('[data-plot] canvas');
    const stats = await page.evaluate(async mode => {
      const { useGraph } = window.__locusGraph;
      const { useScene } = window.__locusScene;
      const host = document.querySelector('[data-plot] canvas').parentElement;
      const rect = host.getBoundingClientRect(), times = [], cameras = [];
      let previous = performance.now();
      const sequences = new Set();
      const off = useScene.subscribe(s => s.result && sequences.add(s.result.seq));
      for (let i = 0; i < 24; i++) {
        host.dispatchEvent(new WheelEvent('wheel', { deltaY: 12, clientX: rect.x + rect.width / 2, clientY: rect.y + rect.height / 2, bubbles: true, cancelable: true }));
        await new Promise(requestAnimationFrame);
        const now = performance.now(); times.push(now - previous); previous = now;
        cameras.push(mode === '2d' ? useGraph.getState().view.xMax : useGraph.getState().camera.zoom);
      }
      off();
      times.sort((a, b) => a - b);
      return { mode, cameraUpdates: new Set(cameras).size, scenePublicationsDuringGesture: sequences.size, endSeq: useScene.getState().result?.seq ?? -1, p95FrameMs: times[Math.floor(times.length * 0.95)] };
    }, mode);
    assert.ok(stats.cameraUpdates >= 20, `${mode}: camera must move throughout the gesture`);
    assert.ok(stats.scenePublicationsDuringGesture >= 2, `${mode}: geometry must keep updating before scrolling stops (${JSON.stringify(stats)})`);
    // Once scrolling stops, the last sample must cover the final view (3D: the final cube).
    if (mode === '3d') await page.waitForFunction(() => {
      const { useScene } = window.__locusScene, { useGraph } = window.__locusGraph;
      const result = useScene.getState().result;
      return !useScene.getState().busy && result?.bounds.x_max === window.__locusScene.cubeHalf(useGraph.getState().camera.zoom);
    }, null, { timeout: 10000 }).catch(() => { throw new Error('3d: geometry must be resampled for the final zoom'); });
    await page.waitForFunction(() => !window.__locusScene.useScene.getState().busy);
    checks.push(stats);
  }
  await page.goto(new URL('/tests/harness/rendering.html', page.url()).href);
  await page.waitForFunction(() => document.querySelector('#status')?.textContent.includes('checks'), null, { timeout: 60000 });
  const rendering = await page.locator('#status').innerText();
  assert.match(rendering, /^All .* rendering checks passed$/);
  assert.deepEqual(errors, []);
  console.log(`PASS: table paste/navigation, live regression, quadratic and 3D wheel zoom. ${rendering}`);
  console.log(JSON.stringify(checks, null, 2));
} finally { await browser.close(); }
