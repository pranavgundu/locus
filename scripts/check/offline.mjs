// The production build working offline: builds the app to a temporary folder, serves it, loads it so the
// service worker installs, goes offline and reloads.
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';

const dist = mkdtempSync(join(tmpdir(), 'locus-offline-'));
const build = (env = {}) => execFileSync(process.execPath, ['node_modules/vite/bin/vite.js', 'build', '--outDir', dist, '--emptyOutDir'], { stdio: ['ignore', 'ignore', 'inherit'], env: { ...process.env, ...env } });
const freePort = () => new Promise((resolve, reject) => {
  const probe = createServer().once('error', reject).listen(0, '127.0.0.1', () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
build();
const port = await freePort(), url = `http://127.0.0.1:${port}`;
const server = spawn(process.execPath, ['node_modules/vite/bin/vite.js', 'preview', '--outDir', dist, '--port', String(port), '--strictPort', '--host', '127.0.0.1'], { stdio: ['ignore', 'ignore', 'inherit'] });
const browser = await chromium.launch({ headless: true });
const failures = [], errors = [];
let checks = 0;
const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push(name); console.error(`FAIL ${name}: ${error}`); }
};
const settled = page => page.waitForFunction(() => { const s = window.__locus?.useScene.getState(); return s?.result && !s.busy; });
const rowErrors = page => page.evaluate(() => [...window.__locus.useScene.getState().result.rows.values()].filter(r => r.error).map(r => r.error));
const cacheNames = page => page.evaluate(() => caches.keys());

try {
  for (let attempt = 0; ; attempt++) {
    try { if ((await fetch(url, { signal: AbortSignal.timeout(1000) })).ok) break; } catch {}
    if (attempt >= 60) throw new Error('preview did not start');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const open = async (query = '') => {
    const page = await context.newPage();
    page.setDefaultTimeout(30_000);
    page.on('pageerror', e => errors.push(String(e)));
    await page.goto(`${url}/${query}`);
    await page.waitForSelector('[data-math-editor]');
    return page;
  };

  let page;
  await check('the first visit installs the worker and keeps the app', async () => {
    page = await open('?perf');
    await page.evaluate(() => navigator.serviceWorker.ready);
    await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
    const names = await cacheNames(page);
    assert.equal(names.length, 1);
    assert.match(names[0], /^locus-[0-9a-f]{12}$/);
    const kept = await page.evaluate(async () => (await (await caches.open((await caches.keys())[0])).keys()).map(r => new URL(r.url).pathname));
    assert.ok(kept.includes('/'), 'the page');
    assert.equal(kept.filter(p => /locus_wasm_bg.*\.wasm$/.test(p)).length, 1, 'one engine');
    assert.equal(kept.filter(p => /mathfield_wasm_bg.*\.wasm$/.test(p)).length, 1, 'the editor');
    assert.ok(!kept.some(p => p.startsWith('/gallery/')), 'no gallery pictures');
  });
  await check('the app is installable', async () => {
    const cdp = await context.newCDPSession(page);
    const { installabilityErrors } = await cdp.send('Page.getInstallabilityErrors');
    assert.deepEqual(installabilityErrors, []);
  });
  await check('offline, a reload still shows the app and an example draws', async () => {
    await context.setOffline(true);
    await page.goto(`${url}/?perf&example=lissajous`);
    await page.waitForSelector('[data-math-editor]');
    await settled(page);
    assert.deepEqual(await rowErrors(page), []);
    assert.ok(await page.evaluate(() => window.__locus.useGraph.getState().rows.length) > 0);
  });
  await check('offline, a 3D example draws too', async () => {
    await page.goto(`${url}/?perf&example=aurora`);
    await page.waitForSelector('[data-math-editor]');
    await settled(page);
    assert.deepEqual(await rowErrors(page), []);
    await context.setOffline(false);
  });

  await check('a new version waits, the open tab keeps its own files, and Reload takes it', async () => {
    const before = (await cacheNames(page))[0];
    await page.goto(`${url}/?perf`);
    await page.waitForSelector('[data-math-editor]');
    build({ LOCUS_SITE_URL: 'https://example.invalid/' }); // changes index.html, so a new version
    await page.evaluate(async () => { await (await navigator.serviceWorker.getRegistration()).update(); });
    await page.waitForSelector('[data-update-offer]');
    const both = await cacheNames(page);
    assert.equal(both.length, 2, 'both versions are kept until the tab takes the new one');
    assert.ok(both.includes(before));
    // The new build no longer has the example catalogue under this name; this tab still loads it.
    for (const f of readdirSync(join(dist, 'assets'))) if (f.startsWith('examples-')) rmSync(join(dist, 'assets', f));
    await page.goto(`${url}/?perf&example=lissajous`);
    await page.waitForSelector('[data-math-editor]');
    await settled(page);
    assert.deepEqual(await rowErrors(page), [], 'the old tab loaded its lazy chunk from the old version');
    // The update offer appears again after the reload (the new worker is still waiting); take it.
    await page.waitForSelector('[data-update-offer]');
    await Promise.all([page.waitForEvent('load'), page.locator('[data-update-offer] button').click()]);
    await page.waitForSelector('[data-math-editor]');
    await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
    const after = await cacheNames(page);
    // The old version's files stay for any other tab still running it (the worker keeps two older versions at most).
    assert.equal(after.length, 2);
    assert.ok(after.includes(before));
    const active = await page.evaluate(async old => {
      const current = (await caches.keys()).find(name => name !== old);
      return !!(await (await caches.open(current)).match(new URL('__activated__', document.baseURI).href));
    }, before);
    assert.ok(active, 'the new version took over');
    assert.equal(await page.locator('[data-update-offer]').count(), 0);
  });

  await check('an embed registers no worker', async () => {
    const fresh = await browser.newContext();
    const embed = await fresh.newPage();
    await embed.goto(`${url}/?embed`);
    await embed.waitForTimeout(1500);
    assert.equal(await embed.evaluate(async () => (await navigator.serviceWorker.getRegistrations()).length), 0);
    assert.deepEqual(await embed.evaluate(() => caches.keys()), []);
    await fresh.close();
  });
  await check('no page errors', async () => { assert.deepEqual(errors, []); });
  await context.close();
} finally {
  await browser.close();
  server.kill();
  rmSync(dist, { recursive: true, force: true });
}
if (failures.length) { console.error(`\n${failures.length} offline check(s) failed`); process.exit(1); }
console.log(`\nAll ${checks} offline checks passed.`);
