// Presentation mode and the `play` / `present` address flags, in the real app. Run with a Vite server via
// LOCUS_URL, or let this script start its own on a free port.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:net';
import { chromium } from 'playwright';

const freePort = () => new Promise((resolve, reject) => {
  const probe = createServer().once('error', reject).listen(0, '127.0.0.1', () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
const port = process.env.LOCUS_URL ? 0 : await freePort();
const url = process.env.LOCUS_URL || `http://127.0.0.1:${port}`;
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', String(port), '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
const errors = [], failures = [];
let checks = 0;
const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push(name); console.error(`FAIL ${name}: ${error}`); }
};
const open = async (query = '', selector = '[data-math-editor]') => {
  const page = await context.newPage();
  page.setDefaultTimeout(30_000);
  page.on('pageerror', e => errors.push(String(e)));
  await page.goto(`${url}/${query}`);
  await page.waitForSelector(selector);
  return page;
};
const sliders = page => page.evaluate(() => window.__locus.useGraph.getState().rows.filter(r => r.kind === 'expression' && r.playing).map(r => r.latex));
const value = (page, prefix) => page.evaluate(p => window.__locus.useGraph.getState().rows.find(r => r.kind === 'expression' && r.latex.startsWith(p))?.latex, prefix);
const visible = (page, selector) => page.locator(selector).first().isVisible();

try {
  for (let attempt = 0; server; attempt++) {
    try { if ((await fetch(url, { signal: AbortSignal.timeout(1000) })).ok) break; } catch {}
    if (attempt >= 80) throw new Error('dev server did not start');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  await check('?play=1 starts the sliders of an example, and they move', async () => {
    const page = await open('?perf&example=lissajous&play=1');
    await page.waitForFunction(() => window.__locus.useGraph.getState().rows.some(r => r.playing));
    const first = await value(page, 'a=');
    await page.waitForTimeout(600);
    assert.notEqual(await value(page, 'a='), first);
    assert.ok((await sliders(page)).length >= 1);
    assert.match(page.url(), /play=1/, 'the flag stays, so a reload plays again');
    assert.doesNotMatch(page.url(), /example=/);
  });
  await check('without the flag nothing plays', async () => {
    const page = await open('?perf&example=lissajous');
    await page.waitForFunction(() => window.__locus.useGraph.getState().rows.length > 2);
    await page.waitForTimeout(500);
    assert.deepEqual(await sliders(page), []);
  });
  await check('a share link with &play=1 opens the graph and plays it', async () => {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: url });
    const source = await open('?perf&example=lissajous');
    await source.waitForFunction(() => window.__locus.useGraph.getState().rows.length > 2);
    await source.getByRole('button', { name: 'Export' }).click();
    await source.getByRole('menuitem', { name: 'Copy share link' }).click();
    await source.waitForTimeout(500);
    const link = await source.evaluate(() => navigator.clipboard.readText());
    assert.match(link, /#g=/);
    const other = await context.newPage();
    other.setDefaultTimeout(30_000);
    await other.goto(`${url}/?perf${link.slice(link.indexOf('#'))}&play=1`);
    await other.waitForFunction(() => window.__locus?.useGraph.getState().rows.some(r => r.playing));
    assert.ok(await other.evaluate(() => window.__locus.useGraph.getState().rows.length) > 2, 'the shared graph opened');
  });
  await check('an embed ignores the flags and plays nothing', async () => {
    const page = await open('?perf&embed&example=lissajous&play=1&present=1', '[data-plot]');
    await page.waitForFunction(() => window.__locus.useGraph.getState().rows.length > 2);
    await page.waitForTimeout(500);
    assert.deepEqual(await sliders(page), []);
  });
  await check('presentation mode hides the toolbar and list, and the graph fills the window', async () => {
    const page = await open('?perf&example=lissajous');
    assert.ok(await visible(page, 'header.graph-toolbar'));
    const normal = await page.locator('[data-plot]').boundingBox();
    await page.getByRole('button', { name: 'Present' }).click();
    assert.equal(await visible(page, 'header.graph-toolbar'), false);
    assert.equal(await visible(page, '.expression-sidebar'), false);
    assert.ok(await visible(page, '[data-present-exit]'));
    const full = await page.locator('[data-plot]').boundingBox();
    assert.ok(full.width >= 1279 && full.height >= 799, `${full.width}x${full.height}`);
    assert.ok(full.width > normal.width);
    // Esc leaves it; so does the button; the list is as it was.
    await page.keyboard.press('Escape');
    assert.ok(await visible(page, 'header.graph-toolbar'));
    assert.ok(await visible(page, '.expression-sidebar'));
    await page.getByRole('button', { name: 'Present' }).click();
    await page.locator('[data-present-exit]').click();
    assert.ok(await visible(page, 'header.graph-toolbar'));
  });
  await check('the keyboard shortcut toggles it, also while typing', async () => {
    const page = await open('?perf&example=lissajous');
    const mac = await page.evaluate(() => /Mac/.test(navigator.platform));
    const chord = mac ? 'Control+Meta+p' : 'Control+Alt+p';
    await page.locator('[data-math-editor]').first().click();
    await page.keyboard.press(chord);
    assert.equal(await visible(page, 'header.graph-toolbar'), false);
    await page.keyboard.press(chord);
    assert.ok(await visible(page, 'header.graph-toolbar'));
  });
  await check('?present=1&play=1 opens straight into a playing presentation', async () => {
    const page = await open('?perf&example=lissajous&present=1&play=1', '[data-present-exit]');
    assert.equal(await visible(page, 'header.graph-toolbar'), false);
    await page.waitForFunction(() => window.__locus.useGraph.getState().rows.some(r => r.playing));
  });
  await check('a phone-sized window presents too', async () => {
    const phone = await browser.newContext({ viewport: { width: 390, height: 780 }, hasTouch: true, isMobile: true });
    const page = await phone.newPage();
    page.on('pageerror', e => errors.push(String(e)));
    await page.goto(`${url}/?perf&example=lissajous&present=1`);
    await page.waitForSelector('[data-present-exit]');
    const box = await page.locator('[data-plot]').boundingBox();
    assert.ok(box.width >= 389 && box.height >= 700, `${box.width}x${box.height}`);
    await phone.close();
  });
  await check('no page errors', async () => { assert.deepEqual(errors, []); });
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) { console.error(`\n${failures.length} presentation check(s) failed`); process.exit(1); }
console.log(`\nAll ${checks} presentation checks passed.`);
process.exit(0);
