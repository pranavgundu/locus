// Version history in the app: a graph that is cleared, replaced by an opened file or left in a hidden tab can
// be brought back from Version history in any tab.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5200';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5200', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const errors = [], failures = [];
let checks = 0;

const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push({ name, error: String(error) }); console.error(`FAIL ${name}: ${error}`); }
};
const openPage = async context => {
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(String(error)));
  await page.goto(url, { timeout: 60_000 });
  await page.waitForSelector('[data-math-editor]');
  await page.evaluate(async () => {
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
    const [{ useGraph }, model, versions] = await Promise.all([import(loaded('/src/state/store.ts')), import(loaded('/src/state/model.ts')), import(loaded('/src/io/versions.ts'))]);
    window.__audit = { useGraph, model, versions };
  });
  return page;
};
/** An edit, as typing makes one. */
const write = (page, title, latex) => page.evaluate(({ title, latex }) => {
  const { useGraph, model } = window.__audit;
  useGraph.getState().commit(() => ({ title, rows: latex.map(l => model.expression(l, 'prussian')) }));
}, { title, latex });
const titles = page => page.evaluate(async () => (await window.__audit.versions.listVersions()).map(v => v.title));
const current = page => page.evaluate(() => { const s = window.__audit.useGraph.getState(); return { title: s.title, latex: s.rows.map(r => r.latex) }; });
const openHistory = async page => {
  await page.getByRole('button', { name: 'File' }).click();
  await page.getByRole('menuitem', { name: 'Version history…' }).click();
  await page.locator('[data-version]').first().waitFor();
};

try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  // A fresh context: its own, empty IndexedDB, shared by its tabs.
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const first = await openPage(context);

  await check('an untouched graph is not saved', async () => {
    await first.evaluate(() => window.__audit.versions.saveVersion());
    assert.deepEqual(await titles(first), []);
  });

  await check('clearing a graph keeps it, and another tab can restore it', async () => {
    await write(first, 'Parabolas', ['y=x^{2}', 'y=2x^{2}']);
    await first.evaluate(() => window.__audit.useGraph.getState().clearAll());
    await first.evaluate(() => window.__audit.versions.listVersions());
    const second = await openPage(context);
    assert.deepEqual(await titles(second), ['Parabolas']);
    await openHistory(second);
    const item = second.locator('[data-version]').filter({ hasText: 'Parabolas' });
    await item.getByText('2 rows').waitFor();
    // The preview shows the rows as math.
    assert.ok(await item.locator('.mf-content').count() >= 2, 'previews');
    await item.getByRole('button', { name: /^Restore Parabolas/ }).click();
    await second.locator('[data-versions]').waitFor({ state: 'detached' });
    assert.deepEqual(await current(second), { title: 'Parabolas', latex: ['y=x^{2}', 'y=2x^{2}'] });
    // One undo step back to the graph the restore replaced.
    await second.evaluate(() => window.__audit.useGraph.getState().undo());
    assert.equal((await current(second)).title, 'Untitled graph');
    await second.close();
  });

  await check('opening a file keeps the graph it replaces', async () => {
    await write(first, 'Unsaved work', ['y=\\sin x']);
    const file = JSON.stringify({ title: 'From a file', rows: [{ id: 'f1', kind: 'expression', latex: 'y=3', color: 'prussian', hidden: false, lineStyle: 'solid', lineWidth: 2.5, opacity: 1 }],
      view: { xMin: -10, xMax: 10, yMin: -7, yMax: 7 } });
    await first.getByLabel('Open graph file').setInputFiles({ name: 'other.locus.json', mimeType: 'application/json', buffer: Buffer.from(file) });
    await first.waitForFunction(() => window.__audit.useGraph.getState().title === 'From a file');
    assert.ok((await titles(first)).includes('Unsaved work'), String(await titles(first)));
  });

  await check('a hidden tab saves its graph', async () => {
    await write(first, 'Before hiding', ['y=1']);
    await first.evaluate(() => {
      Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' });
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await first.waitForFunction(async () => (await window.__audit.versions.listVersions()).some(v => v.title === 'Before hiding'));
    await first.evaluate(() => { delete document.visibilityState; });
  });

  await check('an unchanged graph is saved once', async () => {
    const before = (await titles(first)).length;
    await first.evaluate(() => window.__audit.versions.saveVersion());
    await first.evaluate(() => window.__audit.versions.saveVersion());
    assert.equal((await titles(first)).length, before);
  });

  await check('a duplicated tab starts its own history, a reload keeps it', async () => {
    const docOf = page => page.evaluate(() => sessionStorage.getItem('locus:doc:v1'));
    const original = await docOf(first);
    // Like "Duplicate tab", a page opened by script starts with a copy of this tab's storage.
    const [copy] = await Promise.all([context.waitForEvent('page'), first.evaluate(() => { window.open(location.href); })]);
    await copy.waitForSelector('[data-math-editor]');
    assert.notEqual(await docOf(copy), original);
    await copy.close();
    await first.reload();
    await first.waitForSelector('[data-math-editor]');
    assert.equal(await docOf(first), original);
  });

  await check('restoring continues a graph nobody has open, and copies one another tab is editing', async () => {
    const docOf = page => page.evaluate(() => sessionStorage.getItem('locus:doc:v1'));
    const versionOf = (page, title) => page.evaluate(async title => (await window.__audit.versions.listVersions()).find(v => v.title === title).id, title);
    const restore = (page, id) => page.evaluate(id => window.__audit.versions.restoreVersion(id), id);
    const holder = await openPage(context);
    await write(holder, 'Held graph', ['y=4']);
    await holder.evaluate(() => window.__audit.versions.saveVersion());
    const held = await docOf(holder);
    const other = await openPage(context);
    assert.equal(await restore(other, await versionOf(other, 'Held graph')), null);
    assert.notEqual(await docOf(other), held);
    // Once its tab has moved on, its own history carries on.
    await holder.evaluate(() => window.__audit.useGraph.getState().clearAll());
    assert.equal(await restore(holder, await versionOf(holder, 'Held graph')), null);
    assert.equal(await docOf(holder), held);
    await holder.close();
    await other.close();
  });

  await check('a tab closed straight after an edit is offered back, but not a graph that is still open', async () => {
    const open = await openPage(context);
    await write(open, 'Still open', ['y=5']);
    await open.evaluate(() => window.__audit.versions.saveVersion());
    const closing = await openPage(context);
    await write(closing, 'Closed at once', ['y=6']);
    await closing.close({ runBeforeUnload: true });
    const next = await openPage(context);
    await next.locator('[data-restore-offer]').getByText('Closed at once').waitFor();
    // The newest version now belongs to an open tab.
    await write(open, 'Still open and newer', ['y=7']);
    await open.evaluate(() => window.__audit.versions.saveVersion());
    const last = await next.evaluate(() => window.__audit.versions.lastSessionVersion());
    assert.equal(last?.title, 'Closed at once');
    await next.close();
    await open.close();
  });

  await check('no page errors', async () => assert.deepEqual(errors, []));
  await context.close();
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) {
  console.error(`\n${failures.length} version history check(s) failed`);
  process.exit(1);
}
console.log(`\nAll ${checks} version history checks passed.`);
