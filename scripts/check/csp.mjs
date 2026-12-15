// The production build under its Content Security Policy: builds the app, serves it, and drives the
// features that load code, workers, WebAssembly, images and downloads while recording every
// policy violation. A violation means the policy blocks something the app needs.
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';

const dist = mkdtempSync(join(tmpdir(), 'locus-csp-'));
execFileSync(process.execPath, ['node_modules/vite/bin/vite.js', 'build', '--outDir', dist, '--emptyOutDir'], { stdio: 'ignore' });
const port = 5202, url = `http://127.0.0.1:${port}`;
const server = spawn(process.execPath, ['node_modules/vite/bin/vite.js', 'preview', '--outDir', dist, '--port', String(port), '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const violations = [], errors = [];
const failures = [];
let checks = 0;
const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push(name); console.error(`FAIL ${name}: ${error}`); }
};
const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64');

try {
  for (let attempt = 0; ; attempt++) {
    try { if ((await fetch(url, { signal: AbortSignal.timeout(1000) })).ok) break; } catch {}
    if (attempt >= 60) throw new Error('preview did not start');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, acceptDownloads: true });
  await context.addInitScript(() => {
    document.addEventListener('securitypolicyviolation', e => (window.__violations ??= []).push(`${e.violatedDirective} ${e.blockedURI}`));
  });
  const open = async (query = '') => {
    const page = await context.newPage();
    page.setDefaultTimeout(30_000);
    page.on('pageerror', e => errors.push(String(e)));
    page.on('console', m => { if (/Content Security Policy|Refused to/.test(m.text())) violations.push(m.text()); });
    await page.goto(`${url}/${query}`);
    await page.waitForSelector('[data-math-editor]');
    return page;
  };
  const settled = page => page.waitForFunction(() => { const s = window.__locus?.useScene.getState(); return s?.result && !s.busy; });
  const collect = async page => violations.push(...await page.evaluate(() => window.__violations ?? []));

  await check('the page carries the policy', async () => {
    const page = await open('?perf');
    const meta = await page.locator('meta[http-equiv="Content-Security-Policy"]').getAttribute('content');
    assert.match(meta, /script-src 'self' 'wasm-unsafe-eval'/);
    await settled(page);
    await collect(page);
    await page.close();
  });
  await check('a 2D example draws, with its worker and WebAssembly engine', async () => {
    const page = await open('?perf&example=lissajous');
    await settled(page);
    assert.deepEqual(await page.evaluate(() => [...window.__locus.useScene.getState().result.rows.values()].filter(r => r.error).map(r => r.error)), []);
    await collect(page); await page.close();
  });
  await check('a 3D example draws, and exports as an image', async () => {
    const page = await open('?perf&example=aurora');
    await settled(page);
    await page.getByRole('button', { name: 'Export' }).click();
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('menuitem', { name: 'Export image' }).click()]);
    assert.ok((await download.suggestedFilename()).length > 0);
    await collect(page); await page.close();
  });
  await check('a 2D graph exports as an image and as SVG', async () => {
    const page = await open('?perf&example=implicit-art');
    await settled(page);
    for (const item of ['Export image', 'Export SVG']) {
      await page.getByRole('button', { name: 'Export' }).click();
      const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('menuitem', { name: item }).click()]);
      assert.ok((await download.suggestedFilename()).length > 0);
    }
    await collect(page); await page.close();
  });
  await check('a picture can be added to a graph', async () => {
    const page = await open('?perf');
    await page.locator('input[type=file][accept="image/*"]').setInputFiles({ name: 'dot.png', mimeType: 'image/png', buffer: png });
    await page.waitForTimeout(800);
    await collect(page); await page.close();
  });
  await check('a copied share link opens in another tab', async () => {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: url });
    const page = await open('?perf&example=heart');
    await settled(page);
    await page.getByRole('button', { name: 'Export' }).click();
    await page.getByRole('menuitem', { name: 'Copy share link' }).click();
    await page.waitForTimeout(500);
    const link = await page.evaluate(() => navigator.clipboard.readText());
    assert.match(link, /#g=/);
    const other = await context.newPage();
    other.setDefaultTimeout(30_000);
    await other.goto(link.replace(/^https?:\/\/[^/]+\/[^#]*/, `${url}/?perf`));
    await other.waitForFunction(() => window.__locus?.useGraph.getState().rows.some(r => /y=|\^/.test(r.latex ?? '')));
    await collect(page); await collect(other); await page.close(); await other.close();
  });
  await check('the policy is enforced: an injected inline script does not run', async () => {
    const page = await open('?perf');
    const before = violations.length;
    const ran = await page.evaluate(async () => {
      const script = document.createElement('script');
      script.textContent = 'window.__injected = true';
      document.head.append(script);
      await new Promise(r => setTimeout(r, 200));
      return Boolean(window.__injected);
    });
    assert.equal(ran, false);
    assert.ok((await page.evaluate(() => window.__violations ?? [])).some(v => v.startsWith('script-src')), 'violation reported');
    violations.splice(before); // the one this check caused on purpose
    await page.close();
  });
  await check('no policy violations and no page errors', async () => {
    assert.deepEqual(violations, []);
    assert.deepEqual(errors, []);
  });
  await context.close();
} finally {
  await browser.close();
  server.kill();
}
if (failures.length) { console.error(`\n${failures.length} CSP check(s) failed`); process.exit(1); }
console.log(`\nAll ${checks} CSP checks passed.`);
