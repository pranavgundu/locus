// The 3D view in the real app: point labels and actions, text hidden behind surfaces, contour lines, the lock
// settings, reduced motion, trackpad pinches, a lost WebGL context and a failed download.
// Run against `bun run dev`: LOCUS_URL=http://localhost:1420 node scripts/check/space.mjs
import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://localhost:1420';
const browser = await chromium.launch({ headless: true });
const errors = [], failures = [];
let checks = 0;
const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push(name); console.error(`FAIL ${name}: ${error}`); }
};
const open = async (prepare = async () => {}) => {
  const page = await browser.newPage({ viewport: { width: 1100, height: 760 } });
  page.setDefaultTimeout(20_000);
  page.on('pageerror', e => errors.push(String(e)));
  // Files saved while this runs must not reload the page.
  await page.routeWebSocket(new RegExp(new URL(url).host), () => {});
  await prepare(page);
  await page.goto(new URL('/?perf', url).href);
  await page.waitForFunction(() => window.__locus && document.querySelector('[data-math-editor]'));
  return page;
};
const L = String.raw;
const page = await open();
const graph = page.locator('[aria-label^="3D graph"]');
const show = async (rows, { camera = {}, settings = {} } = {}) => {
  await page.evaluate(({ rows, camera, settings }) => {
    const { useGraph } = window.__locus, s = useGraph.getState();
    const base = window.__row ??= s.rows.find(r => r.kind === 'expression');
    window.__settings ??= s.settings;
    useGraph.setState({ mode: '3d', active: null, focus: null, selection: [],
      rows: rows.map((r, i) => ({ ...base, id: `r${i}`, color: 'prussian', ...(typeof r === 'string' ? { latex: r } : r) })),
      camera: { azimuth: 0.8, elevation: 0.5, zoom: 1, ...camera }, settings: { ...window.__settings, ...settings } });
  }, { rows, camera, settings });
  await page.waitForTimeout(150);
  await page.waitForFunction(() => { const s = window.__locus.useScene.getState(); return s.result?.mode === '3d' && !s.busy; });
  await page.waitForTimeout(400);
};
const camera = () => page.evaluate(() => window.__locus.useGraph.getState().camera);
const latex = i => page.evaluate(i => window.__locus.useGraph.getState().rows[i].latex, i);
/** Pixels with any text in the label canvas, within `size` of the middle of the graph. */
const text = size => page.evaluate(size => {
  const canvas = document.querySelectorAll('[aria-label^="3D graph"] canvas')[1];
  const s = Math.round(size * canvas.width / canvas.clientWidth);
  const data = canvas.getContext('2d').getImageData(canvas.width / 2 - s, canvas.height / 2 - s, 2 * s, 2 * s).data;
  let n = 0;
  for (let i = 3; i < data.length; i += 4) if (data[i] > 0) n++;
  return n;
}, size);
/** Pixels of the graph in the row's blue, or in ink darker than any surface. */
const blue = () => count(false), dark = () => count(true);
const count = async dark => {
  const png = (await graph.screenshot()).toString('base64');
  return page.evaluate(async ({ png, dark }) => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob());
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height), context = canvas.getContext('2d');
    context.drawImage(bitmap, 0, 0);
    const { data } = context.getImageData(0, 0, bitmap.width, bitmap.height);
    let n = 0;
    for (let i = 0; i < data.length; i += 4) if (dark ? data[i] + data[i + 1] + data[i + 2] < 260 : data[i + 2] - data[i] > 60) n++;
    return n;
  }, { png, dark });
};
const middle = async () => { const b = await graph.boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2]; };
const origin = { latex: L`\left(0,0,0\right)`, label: 'HERE', click: 'a->a+1' };

try {
  await check('a labelled point shows its label and runs its action when clicked', async () => {
    await show([origin, 'a=1'], { settings: { noAxes3d: true } });
    assert.ok(await text(60) > 100, 'the label is drawn');
    const [x, y] = await middle();
    await page.mouse.move(x, y);
    assert.equal(await graph.evaluate(e => getComputedStyle(e).cursor), 'pointer');
    await page.mouse.down(); await page.mouse.up();
    await page.waitForFunction(() => window.__locus.useGraph.getState().rows[1].latex === 'a=2');
    // A drag that ends where it began is not a click.
    await page.mouse.down(); await page.mouse.move(x + 60, y, { steps: 4 }); await page.mouse.move(x, y, { steps: 4 });
    await page.waitForTimeout(120); await page.mouse.up(); await page.waitForTimeout(300);
    assert.equal(await latex(1), 'a=2');
  });
  await check('a surface hides the numbers, labels and points behind it, unless it can be seen through', async () => {
    const ball = 'x^2+y^2+z^2=9';
    await show([origin, 'a=1', ball]);
    // The GPU answers what is hidden a little later; a software one takes its time.
    for (let i = 0; i < 40 && await text(50); i++) await page.waitForTimeout(100);
    assert.equal(await text(50), 0, 'nothing is written on the ball');
    const [x, y] = await middle();
    await page.mouse.click(x, y); await page.waitForTimeout(300);
    assert.equal(await latex(1), 'a=1', 'a hidden point cannot be clicked');
    await show([origin, 'a=1', ball], { settings: { translucent: true } });
    assert.ok(await text(50) > 100, 'text shows through a translucent surface');
  });
  await check('contour lines appear on a surface that climbs out of the box', async () => {
    const settings = { noAxes3d: true };
    await show(['z=x^2+y^2'], { settings });
    const plain = await dark();
    await show([{ latex: 'z=x^2+y^2', contours: 5 }], { settings });
    assert.ok(await dark() - plain > 300, 'the lines are drawn');
  });
  await check('2D objects are drawn on the floor', async () => {
    for (const latex of [L`\operatorname{polygon}\left(\left(0,0\right),\left(3,0\right),\left(0,3\right)\right)`, L`\operatorname{vector}\left(\left(0,0\right),\left(4,-3\right)\right)`,
      L`\operatorname{slopefield}\left(x\right)`, L`\operatorname{dotplot}\left(\left[1,2,2,3\right]\right)`]) {
      await show([latex]);
      assert.ok(await blue() > 60, latex);
    }
  });
  await check('Reset view moves only what is not locked', async () => {
    const reset = page.getByRole('button', { name: 'Reset view' });
    await show([], { camera: { azimuth: 1, zoom: 2 }, settings: { noZoom: true } });
    await reset.click();
    assert.equal((await camera()).zoom, 2); assert.notEqual((await camera()).azimuth, 1);
    await show([], { camera: { azimuth: 1, zoom: 2 }, settings: { noRotation: true } });
    await reset.click();
    assert.equal((await camera()).zoom, 1); assert.equal((await camera()).azimuth, 1);
    await show([], { settings: { noRotation: true, noZoom: true } });
    assert.ok(await reset.isDisabled());
  });
  await check('a trackpad pinch zooms once, however the browser reports it', async () => {
    await show([]);
    await graph.evaluate(e => {
      const pinch = (type, scale) => e.dispatchEvent(Object.assign(new Event(type, { bubbles: true, cancelable: true }), { scale }));
      pinch('gesturestart', 1); pinch('gesturechange', 1.5);
      e.dispatchEvent(new WheelEvent('wheel', { ctrlKey: true, deltaY: -40, bubbles: true, cancelable: true }));
      pinch('gesturechange', 2); pinch('gestureend', 2);
    });
    await page.waitForTimeout(150);
    assert.ok(Math.abs((await camera()).zoom - 2) < 1e-9, `${(await camera()).zoom}`);
  });
  await check('a flung cube keeps turning, but not with reduced motion', async () => {
    const fling = async () => {
      await show([]);
      const [x, y] = await middle();
      await page.mouse.move(x - 80, y + 80); await page.mouse.down();
      for (let i = 1; i < 7; i++) { await page.mouse.move(x - 80 + i * 25, y + 80); await page.waitForTimeout(12); }
      await page.mouse.up();
      return (await camera()).spin;
    };
    assert.ok(await fling());
    await page.emulateMedia({ reducedMotion: 'reduce' });
    assert.equal(await fling(), undefined);
    await page.emulateMedia({ reducedMotion: null });
  });
  await check('the focused graph shows a ring over the picture', async () => {
    await show([]);
    await graph.focus(); await page.keyboard.press('ArrowLeft');
    const ring = graph.locator('> div').last();
    assert.notEqual(await ring.evaluate(e => getComputedStyle(e).boxShadow), 'none');
    assert.equal(await ring.evaluate(e => e === e.parentElement.lastElementChild), true, 'nothing is painted over it');
  });
  await check('a WebGL context the browser never gives back is replaced', async () => {
    await show(['z=x^2+y^2']);
    const before = await blue();
    await graph.locator('canvas').first().evaluate(c => { window.__lost = c; c.getContext('webgl2').getExtension('WEBGL_lose_context').loseContext(); });
    await page.waitForFunction(() => !window.__lost.isConnected);
    await page.waitForTimeout(500);
    assert.ok(Math.abs(await blue() - before) < before * 0.05);
  });
  await check('a failed download is reported in place, and Try again works', async () => {
    let offline = true;
    const other = await open(p => p.route(/graph\/Space\.tsx/, route => offline ? route.abort() : route.continue()));
    await other.locator('.graph-mode').getByText('3D', { exact: true }).click();
    const again = other.getByRole('button', { name: 'Try again' });
    await again.waitFor();
    assert.ok(await other.locator('[data-math-editor]').count(), 'the expression list is still there');
    offline = false;
    await again.click();
    await other.locator('[aria-label^="3D graph"]').waitFor();
    await other.close();
  });
  await check('no page errors', async () => assert.deepEqual(errors, []));
} finally {
  await browser.close();
}
if (failures.length) {
  console.error(`\n${failures.length} 3D check(s) failed`);
  process.exit(1);
}
console.log(`\nAll ${checks} 3D checks passed.`);
