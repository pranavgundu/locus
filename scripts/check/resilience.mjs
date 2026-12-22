// What keeps the app usable when something goes wrong: a row that cannot be drawn leaves the other rows
// working, and an offer to bring back the last graph appears in a fresh tab.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5201';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5201', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const failures = [];
let checks = 0;
const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push({ name, error: String(error) }); console.error(`FAIL ${name}: ${error}`); }
};

try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }

  await check('a row that cannot be drawn leaves the other rows working', async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    await page.goto(`${url}/?perf`, { timeout: 60_000 });
    await page.waitForSelector('[data-math-editor]');
    await page.waitForFunction(() => window.__locus);
    // A damaged table, as a bad import could leave: its columns are missing.
    await page.evaluate(() => {
      const { useGraph } = window.__locus;
      const { rows } = useGraph.getState();
      useGraph.setState({ rows: [...rows, { id: 'broken', kind: 'table' }] });
    });
    await page.locator('[data-row-crashed="broken"]').waitFor();
    assert.ok(await page.locator('[data-math-editor]').count() >= 1, 'the other rows are still there');
    assert.ok(await page.getByRole('textbox', { name: 'Graph title' }).isVisible(), 'the toolbar is still there');
    await page.locator('[data-row-crashed="broken"]').getByRole('button', { name: 'Delete row' }).click();
    await page.locator('[data-row-crashed="broken"]').waitFor({ state: 'detached' });
    await context.close();
  });
  // A fresh context has its own empty IndexedDB, shared by its tabs.
  const open = async (context, query = '') => {
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    await page.goto(`${url}/${query}`, { timeout: 60_000 });
    await page.waitForSelector('[data-math-editor]');
    return page;
  };
  const listTitles = page => page.evaluate(async () => {
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
    const versions = await import(loaded('/src/io/versions.ts'));
    return (await versions.listVersions()).map(v => v.title);
  });

  await check('a new tab offers the graph the last tab left, and restores only when asked', async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const first = await open(context);
    await first.getByRole('textbox', { name: 'Graph title' }).fill('Offer me');
    await first.evaluate(() => {
      Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' });
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await first.waitForFunction(async () => {
      const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
      return (await (await import(loaded('/src/io/versions.ts'))).listVersions()).some(v => v.title === 'Offer me');
    });
    await first.close();

    const second = await open(context);
    const offer = second.locator('[data-restore-offer]');
    await offer.waitFor();
    assert.match(await offer.innerText(), /Offer me/);
    // Nothing came back by itself.
    assert.equal(await second.getByRole('textbox', { name: 'Graph title' }).inputValue(), 'Untitled graph');
    await offer.getByRole('button', { name: 'Restore' }).click();
    await offer.waitFor({ state: 'detached' });
    await second.waitForFunction(() => document.querySelector('input[aria-label="Graph title"]')?.value === 'Offer me');

    // A graph still open in another tab was not left, so it is not offered until that tab closes.
    const beside = await open(context);
    await beside.waitForTimeout(600);
    assert.equal(await beside.locator('[data-restore-offer]').count(), 0);
    await beside.close();
    await second.close();

    // Dismissing sticks for the tab, even across a reload.
    const third = await open(context);
    await third.locator('[data-restore-offer]').waitFor();
    await third.getByRole('button', { name: 'Dismiss' }).click();
    await third.reload();
    await third.waitForSelector('[data-math-editor]');
    await third.waitForTimeout(600);
    assert.equal(await third.locator('[data-restore-offer]').count(), 0);

    // An address that opens a graph of its own is not an empty start.
    const example = await open(context, '?example=lissajous');
    await example.waitForTimeout(800);
    assert.equal(await example.locator('[data-restore-offer]').count(), 0);
    assert.ok((await listTitles(example)).includes('Offer me'));
    await context.close();
  });
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) {
  console.error(`\n${failures.length} resilience check(s) failed`);
  process.exit(1);
}
console.log(`\nAll ${checks} resilience checks passed.`);
