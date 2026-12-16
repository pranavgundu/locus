// Feedback and discoverability, in the real app: the slow-graph notice with Stop (an artificially heavy
// row), the Cmd/Ctrl+K function palette, suggestions and the signature line while typing, and the
// did-you-mean under a misspelled name. Needs the wasm build with the `catalog` operation.
// Run: LOCUS_URL=http://127.0.0.1:5430 node scripts/check/discover.mjs   (or let it start Vite on 5197)
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5197';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5197', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const errors = [], failures = [];
const check = async (name, run) => {
  try { await run(); console.log(`PASS ${name}`); }
  catch (error) { failures.push(name); console.error(`FAIL ${name}: ${error}`); }
};
try {
  for (let attempt = 0; ; attempt++) {
    try { const r = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (r.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(r => setTimeout(r, 250));
  }
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  page.setDefaultTimeout(15_000);
  page.on('pageerror', e => errors.push(String(e)));
  await page.addInitScript(() => Object.defineProperty(Navigator.prototype, 'platform', { get: () => 'Win32' }));
  await page.goto(`${url}/?perf`, { timeout: 60_000 });
  await page.waitForSelector('[data-math-editor]');
  await page.waitForFunction(() => window.__locus);
  const setRows = rows => page.evaluate(async rows => {
    const loaded = n => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === n) || n;
    const model = await import(loaded('/src/state/model.ts'));
    window.__locus.useGraph.getState().commit(() => ({ title: 't', rows: rows.map(r => model.expression(r, 'prussian')) }));
  }, rows);
  const latexOf = () => page.evaluate(() => window.__locus.useGraph.getState().rows.map(r => r.latex));
  const settled = () => page.waitForFunction(() => { const s = window.__locus.useScene.getState(); return s.result && !s.busy; });
  const editLast = async () => {
    await page.locator('[data-math-editor]').last().click();
    await page.keyboard.press('End');
  };

  await check('slow graph: notice after the threshold, Stop keeps the last picture, editing recovers', async () => {
    await setRows(['y=x^{2}']); await settled();
    await setRows(['y=x^{2}', 'y=\\sum_{n=1}^{200}\\sum_{m=1}^{200}\\frac{\\sin\\left(nmx\\right)}{nm}']);
    assert.equal(await page.locator('[data-slow]').count(), 0, 'nothing at once');
    await page.waitForSelector('[data-slow=slow]', { timeout: 8000 });
    assert.match(await page.locator('[data-slow]').innerText(), /Still drawing… \d+ s[\s\S]*Stop/);
    await page.getByRole('button', { name: 'Stop' }).click();
    await page.waitForSelector('[data-slow=stopped]');
    const s = await page.evaluate(() => { const st = window.__locus.useScene.getState(); return { busy: st.busy, rows: st.result.rows.size, failure: st.failure }; });
    assert.deepEqual(s, { busy: false, rows: 1, failure: null });
    await setRows(['y=x^{2}', 'y=x']);
    await page.waitForFunction(() => { const s = window.__locus.useScene.getState(); return s.result?.rows.size === 2 && !s.busy && !s.stopped; });
    assert.equal(await page.locator('[data-slow]').count(), 0);
  });

  await check('palette: Ctrl+K searches the engine catalog and inserts with room for the arguments', async () => {
    await setRows(['']); await settled();
    await editLast();
    await page.keyboard.press('Control+k');
    await page.getByRole('dialog').waitFor();
    await page.getByLabel('Search functions').fill('atan2');
    await page.waitForSelector('[data-function=atan2]');
    assert.match(await page.locator('[data-function=atan2]').first().innerText(), /atan2\(y, x\)/);
    await page.keyboard.press('Enter');
    await page.waitForSelector('[role=dialog]', { state: 'detached' });
    await page.keyboard.type('1');
    await page.keyboard.press('ArrowRight');
    await page.keyboard.type('2');
    const [latex] = await latexOf();
    assert.equal(latex, '\\operatorname{atan2}\\left(1,2\\right)');
    // searching by what it does
    await page.keyboard.press('Control+k');
    await page.getByLabel('Search functions').fill('sine of');
    assert.ok(await page.locator('[data-function=sin]').count());
    await page.keyboard.press('Escape');
  });

  await check('suggestions: typed letters list matches, Tab completes, Esc dismisses', async () => {
    await setRows(['']); await settled();
    await editLast();
    await page.keyboard.type('hist');
    await page.waitForSelector('[data-hint=complete] [data-suggestion=histogram]');
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('[data-hint]').count(), 0);
    await page.keyboard.type('o');
    // dismissed for this word
    assert.equal(await page.locator('[data-hint=complete]').count(), 0);
    await setRows(['']); await settled(); await editLast();
    await page.keyboard.type('medi');
    await page.waitForSelector('[data-suggestion=median]');
    await page.keyboard.press('Tab');
    const [latex] = await latexOf();
    assert.match(latex, /median/);
    await page.waitForSelector('[data-hint=call]');
    assert.match(await page.locator('[data-hint=call]').innerText(), /median\(list\)/);
  });

  await check('completing over letters the editor already converted (sin -> sinh, asin -> asinh)', async () => {
    for (const [typed, name] of [['sin', 'sinh'], ['asin', 'asinh'], ['atan', 'atan2'], ['arccs', 'arccsch']]) {
      await setRows(['']); await settled(); await editLast();
      await page.keyboard.type(typed);
      await page.waitForSelector(`[data-suggestion=${name}]`);
      const n = await page.locator('[data-suggestion]').count();
      for (let i = 0; i < n; i++) {
        if ((await page.locator('[data-suggestion][aria-selected=true]').getAttribute('data-suggestion')) === name) break;
        await page.keyboard.press('ArrowDown');
      }
      await page.keyboard.press('Tab');
      const [latex] = await latexOf();
      // The editor stores a name LaTeX knows (sinh) as the command, any other as an operator name.
      assert.ok(latex.startsWith(`\\operatorname{${name}}\\left(`) || latex.startsWith(`\\${name}\\left(`), `${typed} -> ${latex}`);
    }
  });

  await check('no suggestions inside an exponent, so Tab still leaves it', async () => {
    await setRows(['']); await settled(); await editLast();
    await page.keyboard.type('e^ex');
    assert.equal(await page.locator('[data-hint=complete]').count(), 0);
    await page.keyboard.press('Tab');
    await page.keyboard.type('+1');
    assert.equal((await latexOf())[0], 'e^{ex}+1');
  });

  await check('signature line follows the argument the caret is in', async () => {
    await setRows(['']); await settled(); await editLast();
    await page.keyboard.type('ncr(5,');
    await page.waitForSelector('[data-hint=call]');
    const bold = await page.locator('[data-hint=call] .font-bold').innerText();
    assert.equal(bold, 'r');
  });

  await check('Stopped clears when the view moves', async () => {
    await setRows(['y=x^{2}', 'y=\\sum_{n=1}^{200}\\sum_{m=1}^{200}\\frac{\\sin\\left(nmx\\right)}{nm}']);
    await page.waitForSelector('[data-slow=slow]', { timeout: 8000 });
    await page.getByRole('button', { name: 'Stop' }).click();
    await page.waitForSelector('[data-slow=stopped]');
    await setRows(['y=x^{2}']); await settled();
    assert.equal(await page.locator('[data-slow]').count(), 0);
  });

  await check('a misspelled name gets a did-you-mean, and a bracket error links the guide', async () => {
    await setRows(['y=sinn\\left(x\\right)']);
    await page.waitForSelector('[data-typo=sinn]');
    assert.match(await page.locator('[data-typo=sinn]').innerText(), /Did you mean “sin”\?/);
    await setRows(['\\left(1+2']);
    await page.waitForSelector('[data-problem] a');
    assert.match(await page.locator('[data-problem]').innerText(), /bracket[\s\S]*See the guide/);
    assert.match(await page.locator('[data-position]').innerText(), /▸/);
  });
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) { console.error(`\n${failures.length} failed: ${failures.join('; ')}`); process.exit(1); }
console.log('\nAll discoverability checks passed');
