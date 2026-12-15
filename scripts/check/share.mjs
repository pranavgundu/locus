// Share links: Export > Copy share link puts a link on the clipboard that carries the whole graph;
// opening it in another page loads that graph, pasting a link into an open page loads it too, the
// address is cleaned afterwards, and a broken link says so and changes nothing. Run with a Vite
// server via LOCUS_URL, or let this script start its own on 5199.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5199';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5199', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const errors = [], failures = [];
let checks = 0;

const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push({ name, error: String(error) }); console.error(`FAIL ${name}: ${error}`); }
};
/** The graph's title and expression sources, read from the live store. */
const read = page => page.evaluate(async () => {
  const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
  const { useGraph } = await import(loaded('/src/state/store.ts'));
  const s = useGraph.getState();
  return { title: s.title, latex: s.rows.filter(r => r.kind === 'expression').map(r => r.latex) };
});
const open = async (context, address) => {
  const page = await context.newPage();
  page.on('pageerror', error => errors.push(String(error)));
  await page.goto(address, { timeout: 60_000 });
  await page.waitForSelector('[data-math-editor]');
  return page;
};

try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, permissions: ['clipboard-read', 'clipboard-write'] });
  const first = await open(context, url);
  let link = '';

  await check('Copy share link puts a link carrying the graph on the clipboard', async () => {
    await first.evaluate(async () => {
      const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
      const [{ useGraph }, model] = await Promise.all([import(loaded('/src/state/store.ts')), import(loaded('/src/state/model.ts'))]);
      useGraph.setState({ title: 'Shared graph', rows: [model.expression('y=x^{2}', 'prussian', { id: 'one' }), model.expression('y=\\sin\\left(x\\right)', 'ink', { id: 'two' })], selection: [], focus: null, active: null, past: [], future: [] });
    });
    await first.getByRole('button', { name: 'Export' }).click();
    await first.getByRole('menuitem', { name: 'Copy share link' }).click();
    await first.getByText('Link copied').waitFor();
    link = await first.evaluate(() => navigator.clipboard.readText());
    assert.ok(link.startsWith(`${url}/#g=1.`) || link.startsWith(`${url}#g=1.`), link);
    assert.ok(link.length < 2000, `a small graph makes a short link, got ${link.length}`);
  });

  await check('opening the link in a new page loads the graph and cleans the address', async () => {
    const page = await open(context, link);
    await page.waitForFunction(() => document.querySelector('input[aria-label="Graph title"]')?.value === 'Shared graph');
    assert.deepEqual((await read(page)).latex, ['y=x^{2}', 'y=\\sin\\left(x\\right)']);
    assert.equal(new URL(page.url()).hash, '', 'the fragment is removed from the address');
    // A reload keeps the loaded graph instead of reopening the link.
    await page.reload();
    await page.waitForSelector('[data-math-editor]');
    assert.equal((await read(page)).title, 'Shared graph');
    await page.close();
  });

  await check('pasting a link into an open page replaces its graph', async () => {
    const page = await open(context, url);
    await page.evaluate(async () => {
      const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
      const { useGraph } = await import(loaded('/src/state/store.ts'));
      useGraph.setState({ title: 'Mine' });
    });
    await page.evaluate(hash => { location.hash = hash; }, new URL(link).hash);
    await page.waitForFunction(() => document.querySelector('input[aria-label="Graph title"]')?.value === 'Shared graph');
    assert.equal(new URL(page.url()).hash, '');
    await page.close();
  });

  await check('a broken link says so and changes nothing', async () => {
    const page = await open(context, `${url}/#g=1.AAAA`);
    await page.getByRole('alert').filter({ hasText: /damaged|not a Locus graph/ }).waitFor();
    assert.equal((await read(page)).title, 'Untitled graph');
    assert.equal(new URL(page.url()).hash, '');
    await page.close();
  });

  await check('no page errors', async () => assert.deepEqual(errors, []));
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) {
  console.error(`\n${failures.length} share check(s) failed`);
  process.exit(1);
}
console.log(`\nAll ${checks} share checks passed.`);
