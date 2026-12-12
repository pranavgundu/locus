import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const browser = await chromium.launch({ headless: true });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
const errors = [];
page.on('pageerror', error => errors.push(String(error)));
await page.addInitScript(() => {
  window.__featureDots = new WeakMap();
  const arc = CanvasRenderingContext2D.prototype.arc, clear = CanvasRenderingContext2D.prototype.clearRect;
  CanvasRenderingContext2D.prototype.clearRect = function (...args) {
    window.__featureDots.set(this.canvas, []); return clear.apply(this, args);
  };
  CanvasRenderingContext2D.prototype.arc = function (...args) {
    if (args[2] === 4.5) {
      const dots = window.__featureDots.get(this.canvas) || [];
      dots.push({ x: args[0], y: args[1] }); window.__featureDots.set(this.canvas, dots);
    }
    return arc.apply(this, args);
  };
});
try {
  await page.goto(process.env.LOCUS_URL || 'http://127.0.0.1:1420');
  await page.waitForSelector('[data-math-editor]');
  await page.evaluate(async () => {
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(url => new URL(url).pathname === name) || name;
    const [{ useGraph }, { useScene }, model, { pool }] = await Promise.all([
      import(loaded('/src/state/store.ts')), import(loaded('/src/engine/scene.ts')), import(loaded('/src/state/model.ts')), import(loaded('/src/engine/backend/runtime.ts')),
    ]);
    window.__points = { useGraph, useScene, model, pool };
  });
  const fixture = async (latex, span) => {
    await page.getByRole('textbox', { name: 'Graph title', exact: true }).focus();
    await page.evaluate(({ latex, span }) => {
      const { useGraph, model } = window.__points;
      useGraph.setState({ rows: [model.expression(latex, 'oxblood', { id: 'g' })], selection: [], past: [], future: [], lastEdit: null,
        settings: { ...model.DEFAULT_SETTINGS, lockAspect: false, fractions: false },
        view: { xMin: -span, xMax: span, yMin: -2, yMax: 2 } });
    }, { latex, span });
    await page.waitForFunction(latex => window.__points.useScene.getState().result?.doc.expressions[0]?.source === latex && !window.__points.useScene.getState().busy, latex);
  };
  // These checks inspect the dots the canvas actually draws, not an internal
  // React state or the geometric sampler's output alone.
  const waitForMinimum = async () => {
    await page.waitForFunction(() => {
      const { useGraph } = window.__points, view = useGraph.getState().view;
      const canvas = document.querySelector('[data-plot] canvas:last-of-type');
      if (!canvas) return false;
      const rect = canvas.getBoundingClientRect();
      return (window.__featureDots.get(canvas) || []).some(p => {
        const x = view.xMin + p.x / rect.width * (view.xMax - view.xMin);
        const y = view.yMax - p.y / rect.height * (view.yMax - view.yMin);
        return Math.abs(x - 0.37) < 1e-7 && Math.abs(y - 0.23) < 1e-8;
      });
    }, null, { timeout: 5000 });
  };
  for (const span of [5, 1000, 50000]) {
    const latex = 'y=(x-0.37)^2+0.23';
    await fixture(latex, span);
    await page.locator('[data-row="g"] [data-math-editor]').click();
    await waitForMinimum();
    const box = await page.locator('[data-plot]').boundingBox();
    await page.mouse.move(box.x + (0.37 + span) / (2 * span) * box.width, box.y + (2 - 0.23) / 4 * box.height);
    await page.getByText('Local minimum', { exact: true }).waitFor();
    assert.match(await page.getByText('Local minimum', { exact: true }).locator('..').innerText(), /^\(0\.37, 0\.23\)/);
    console.log(`PASS exact minimum and stable label at viewport span ${2 * span}`);
  }

  await fixture('x^2+y^2=1', 10);
  await page.evaluate(() => {
    const { useScene } = window.__points;
    const result = useScene.getState().result, rows = new Map(result.rows), row = rows.get('g');
    rows.set('g', { ...row, graph: { ...row.graph, contours: [], styled_contours: [], segments: [] } });
    useScene.setState({ result: { ...result, rows } });
  });
  await page.locator('[data-row="g"] [data-math-editor]').click();
  await page.waitForFunction(() => {
    const canvas = document.querySelector('[data-plot] canvas:last-of-type');
    return (window.__featureDots.get(canvas) || []).length >= 4;
  }, null, { timeout: 5000 });
  console.log('PASS implicit-curve features appear even when the shader preview has no contours');

  // The heart's repeated axis roots are deliberately ill-conditioned for
  // contour interpolation. Check the final canvas positions and hover labels.
  for (const span of [2, 5, 20]) {
    await fixture('(x^2+y^2-1)^3-x^2y^3=0', span);
    await page.locator('[data-row="g"] [data-math-editor]').click();
    await page.waitForFunction(() => {
      const canvas = document.querySelector('[data-plot] canvas:last-of-type');
      if (!canvas) return false;
      const rect = canvas.getBoundingClientRect(), view = window.__points.useGraph.getState().view;
      const points = (window.__featureDots.get(canvas) || []).map(p => ({
        x: view.xMin + p.x / rect.width * (view.xMax - view.xMin),
        y: view.yMax - p.y / rect.height * (view.yMax - view.yMin),
      }));
      return [[1, 0], [-1, 0], [0, 1], [0, -1]].every(([x, y]) => points.some(p => Math.hypot(p.x-x, p.y-y) < 1e-9));
    }, null, { timeout: 10000 });
    const points = await page.evaluate(() => {
      const canvas = document.querySelector('[data-plot] canvas:last-of-type');
      const rect = canvas.getBoundingClientRect(), view = window.__points.useGraph.getState().view;
      return (window.__featureDots.get(canvas) || []).map(p => ({
        x: view.xMin + p.x / rect.width * (view.xMax - view.xMin),
        y: view.yMax - p.y / rect.height * (view.yMax - view.yMin),
      }));
    });
    for (const { x, y } of points) {
      const residual = (x*x+y*y-1)**3-x*x*y**3;
      assert.ok(Math.abs(residual) < 1e-10, `off-curve heart dot (${x}, ${y})`);
    }
    for (let i = 0; i < points.length; i++) {
      assert.ok(points.slice(i+1).every(p => Math.hypot(points[i].x-p.x, points[i].y-p.y) > 1e-10), 'duplicate heart markers');
    }
    const box = await page.locator('[data-plot]').boundingBox();
    for (const [x, y, label] of [[1, 0, 'x-intercept'], [-1, 0, 'x-intercept'], [0, 1, 'y-intercept'], [0, -1, 'y-intercept']]) {
      await page.mouse.move(box.x + (x+span)/(2*span)*box.width, box.y + (2-y)/4*box.height);
      await page.getByText(label, { exact: true }).waitFor();
      assert.ok((await page.getByText(label, { exact: true }).locator('..').innerText()).replaceAll('−', '-').startsWith(`(${x}, ${y})`));
    }
    console.log(`PASS heart intercepts, on-curve dots and labels at viewport span ${2*span}`);
  }

  await fixture('y=(x-0.37)^4+0.23', 5);
  await page.evaluate(() => {
    const { useScene, pool } = window.__points;
    const run = pool.run.bind(pool);
    window.__points.restorePool = () => { pool.run = run; };
    pool.run = (message, ...args) => {
      if (message.action === 'execute' && message.request.operation === 'refine_key_points') {
        return new Promise((resolve, reject) => setTimeout(() => run(message, ...args).then(resolve, reject), 250));
      }
      return run(message, ...args);
    };
    window.__points.updates = 0;
    window.__points.timer = setInterval(() => {
      const result = useScene.getState().result;
      useScene.setState({ result: { ...result, rows: new Map(result.rows) } });
      window.__points.updates++;
    }, 25);
  });
  try {
    await page.locator('[data-row="g"] [data-math-editor]').click();
    await waitForMinimum();
    assert.ok(await page.evaluate(() => window.__points.updates > 0));
    console.log('PASS precise points finish while background geometry keeps publishing');
  } finally {
    await page.evaluate(() => { clearInterval(window.__points.timer); window.__points.restorePool(); });
  }
  await page.getByRole('radio', { name: '3D', exact: true }).click();
  await page.waitForFunction(() => window.__points.useScene.getState().result?.mode === '3d' && !window.__points.useScene.getState().busy);
  await page.getByRole('radio', { name: '2D', exact: true }).click();
  await waitForMinimum();
  console.log('PASS selected features reappear after switching back from 3D');
  assert.deepEqual(errors, []);
  console.log('All key-point zoom and latency checks passed.');
} finally { await browser.close(); }
