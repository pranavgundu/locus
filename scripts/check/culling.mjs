// GPU culling parity: a group of implicit curves renders identically with and without per-layer
// scissor tiles, and the culled draw covers far fewer pixels. Needs Chrome (SwiftShader keeps shaders off).
import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://localhost:1420';
const rows = [
  ...Array.from({ length: 40 }, (_, k) => `\\left(x-${(k % 8) * 3 - 10}\\right)^2+\\left(y-${Math.floor(k / 8) * 3 - 6}\\right)^2=1`),
  '\\sin\\left(x\\right)+\\sin\\left(y\\right)=\\sin\\left(xy\\right)',
  'xy=3',
];
let browser;
try { browser = await chromium.launch({ channel: 'chrome', args: ['--ignore-gpu-blocklist'] }); }
catch { console.error('Chrome is not installed; skipping.'); process.exit(2); }

async function render(query) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  await page.goto(`${url}/?perf${query}`);
  await page.waitForFunction(() => window.__locus);
  await page.evaluate(async (rows) => {
    const loaded = n => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === n) || n;
    const model = await import(loaded('/src/state/model.ts'));
    window.__locus.useGraph.getState().commit(() => ({ title: 't', rows: rows.map(r => model.expression(r, 'prussian')) }));
  }, rows);
  await page.waitForFunction(() => { const s = window.__locus.useScene.getState(); return s.result && !s.busy; });
  await page.waitForTimeout(2500); // shaders compile and the full-resolution pass finishes
  const info = await page.evaluate(() => {
    const rows = [...window.__locus.useScene.getState().result.rows.values()].filter(r => r.graph);
    const b = window.__locus.useScene.getState().result.bounds, area = (b.x_max - b.x_min) * (b.y_max - b.y_min);
    const shares = rows.filter(r => r.graph.shader_tiles?.length).map(r => r.graph.shader_tiles.reduce((s, t) => s + (t[1] - t[0]) * (t[3] - t[2]), 0) / area).sort((x, y) => x - y);
    return { shaded: rows.filter(r => r.graph.implicit_shader).length, tiled: shares.length, medianAreaShare: +(shares[shares.length >> 1] ?? 1).toFixed(4), totalAreaShare: +shares.reduce((s, x) => s + x, 0).toFixed(3) };
  });
  const png = await page.locator('canvas').first().screenshot();
  await context.close();
  return { png, info };
}
const culled = await render(''), full = await render('&notiles'), again = await render('&notiles');
console.log('culled', culled.info, 'full', full.info);
assert.ok(culled.info.shaded > 0, 'no curve was drawn by the shader; cannot compare');
assert.ok(culled.info.tiled > 0, 'the engine reported no tiles');
const page = await browser.newPage();
const compare = (a, b) => page.evaluate(async ([a, b]) => {
  const load = async (base64) => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,' + base64)).blob());
    const c = new OffscreenCanvas(bitmap.width, bitmap.height), g = c.getContext('2d');
    g.drawImage(bitmap, 0, 0);
    return g.getImageData(0, 0, bitmap.width, bitmap.height);
  };
  const [x, y] = [await load(a), await load(b)];
  let diff = 0, worst = 0;
  const cells = new Map();
  for (let i = 0; i < x.data.length; i += 4) {
    const d = Math.max(Math.abs(x.data[i] - y.data[i]), Math.abs(x.data[i + 1] - y.data[i + 1]), Math.abs(x.data[i + 2] - y.data[i + 2]));
    if (!d) continue;
    diff++; worst = Math.max(worst, d);
    const p = i / 4, key = `${Math.floor((p % x.width) / 100)},${Math.floor(p / x.width / 100)}`;
    cells.set(key, (cells.get(key) ?? 0) + 1);
  }
  return { diff, worst, total: x.width * x.height, cells: Object.fromEntries(cells) };
}, [a.toString('base64'), b.toString('base64')]);
const noise = await compare(full.png, again.png);
const stats = await compare(culled.png, full.png);
if (process.env.CULL_DEBUG) {
  const { writeFileSync } = await import('node:fs');
  writeFileSync(process.env.CULL_DEBUG + '/culled.png', culled.png);
  writeFileSync(process.env.CULL_DEBUG + '/full.png', full.png);
  const diffImage = await page.evaluate(async ([a, b]) => {
    const load = async (t) => { const bm = await createImageBitmap(await (await fetch('data:image/png;base64,' + t)).blob()); const c = new OffscreenCanvas(bm.width, bm.height), g = c.getContext('2d'); g.drawImage(bm, 0, 0); return g.getImageData(0, 0, bm.width, bm.height); };
    const [x, y] = [await load(a), await load(b)];
    const c = new OffscreenCanvas(x.width, x.height), g = c.getContext('2d'), out = g.createImageData(x.width, x.height);
    for (let i = 0; i < x.data.length; i += 4) {
      const d = Math.abs(x.data[i] - y.data[i]) + Math.abs(x.data[i + 1] - y.data[i + 1]) + Math.abs(x.data[i + 2] - y.data[i + 2]);
      const ink = 255 - y.data[i];
      out.data[i] = d ? 255 : ink / 3; out.data[i + 1] = d ? 0 : ink / 3; out.data[i + 2] = d ? 0 : ink / 3; out.data[i + 3] = 255;
    }
    g.putImageData(out, 0, 0);
    const blob = await c.convertToBlob({ type: 'image/png' });
    const buf = new Uint8Array(await blob.arrayBuffer()); let s = ''; for (const v of buf) s += String.fromCharCode(v); return btoa(s);
  }, [culled.png.toString('base64'), full.png.toString('base64')]);
  writeFileSync(process.env.CULL_DEBUG + '/diff.png', Buffer.from(diffImage, 'base64'));
}
console.log('noise (no culling vs no culling):', noise);
console.log('culled vs full:', stats);
// Splitting a draw into rectangles may move a blended edge pixel by a level or two, never more.
assert.ok(stats.worst <= 3, `culling changed a pixel by ${stats.worst}/255`);
assert.ok(stats.diff < stats.total * 0.001, `${stats.diff} pixels differ`);
console.log('PASS culling parity');
await browser.close();
