// The frame around the graph, in the real app: where the keyboard goes when dialogs, menus and presentation
// mode close, the settings fields, the palette, messages, and windows too small for a dialog. Run with a Vite
// server via LOCUS_URL, or let this script start its own on a free port. LOCUS_BROWSER picks the engine.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:net';
import playwright from 'playwright';

const freePort = () => new Promise((resolve, reject) => {
  const probe = createServer().once('error', reject).listen(0, '127.0.0.1', () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
const port = process.env.LOCUS_URL ? 0 : await freePort();
const url = process.env.LOCUS_URL || `http://127.0.0.1:${port}`;
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', String(port), '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const only = process.argv[2];
const browser = await playwright[process.env.LOCUS_BROWSER || 'chromium'].launch({ headless: true });
const errors = [], failures = [];
let checks = 0, page, current = '';
const open = async (query = '', { rows, settings, ...options } = {}) => {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, ...options });
  page = await context.newPage();
  page.setDefaultTimeout(30_000);
  page.on('pageerror', e => errors.push(`${current}: ${e.stack}`));
  // Other work on the source must not reload the page halfway through a check.
  if (process.env.LOCUS_URL) await page.routeWebSocket(new RegExp(new URL(url).host), () => {});
  await page.goto(`${url}/?perf${query}`, { timeout: 60_000 });
  await page.waitForSelector('[data-plot]');
  if (rows || settings) await page.evaluate(({ rows, settings }) => {
    const { useGraph } = window.__locus, s = useGraph.getState(), [blank] = s.rows;
    useGraph.setState({ ...(rows && { rows: rows.map((r, i) => r.kind ? r : { ...blank, id: `r${i}`, latex: r }) }), settings: { ...s.settings, ...settings }, past: [], future: [], focus: null, selection: [] });
  }, { rows, settings });
  await page.waitForTimeout(150);
};
const check = async (name, run) => {
  if (only && !name.includes(only)) return;
  current = name;
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push(name); console.error(`FAIL ${name}: ${error}`); }
  finally { await page?.context().close(); page = undefined; }
};
const state = pick => page.evaluate(`(${pick})(window.__locus.useGraph.getState())`);
const latex = () => state(s => s.rows.map(r => r.latex ?? r.kind));
const edit = async id => { await page.locator(`[data-row="${id}"] [data-math-editor]`).first().click(); await page.keyboard.press('End'); };
const focused = () => page.evaluate(() => { const a = document.activeElement; return a?.closest('[data-row]')?.dataset.row ?? a?.getAttribute('aria-label') ?? a?.tagName; });
const button = name => page.getByRole('button', { name, exact: true });
const dialog = name => page.getByRole('dialog', { name });
const mac = process.platform === 'darwin';
const K = { mod: mac ? 'Meta' : 'Control', app: mac ? 'Control+Meta' : 'Control+Alt' };
const settled = () => page.waitForTimeout(120);

try {
  for (let attempt = 0; server; attempt++) {
    try { if ((await fetch(url, { signal: AbortSignal.timeout(1000) })).ok) break; } catch {}
    if (attempt >= 80) throw new Error('dev server did not start');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  await check('an empty graph takes typing at once, and so does a new one', async () => {
    await open();
    await page.keyboard.type('y=x');
    assert.deepEqual(await latex(), ['y=x']);
    await button('File').click();
    await page.getByRole('menuitem', { name: 'New graph' }).click();
    await button('New graph').click();
    await settled();
    await page.keyboard.type('y=2');
    assert.deepEqual(await latex(), ['y=2']);
  });
  await check('closing a dialog gives the keyboard back to the editor', async () => {
    await open('', { rows: ['y=x', 'y=2'] });
    for (const key of [`${K.mod}+/`, `${K.mod}+k`, 'Control+Shift+l']) {
      await edit('r0');
      await page.keyboard.press(key);
      await page.getByRole('dialog').waitFor();
      await page.keyboard.press('Escape');
      await page.getByRole('dialog').waitFor({ state: 'hidden' });
      await settled();
      assert.equal(await focused(), 'r0', key);
      await page.keyboard.type('+1');
      await page.keyboard.press('Backspace'); await page.keyboard.press('Backspace');
      assert.deepEqual(await latex(), ['y=x', 'y=2'], key);
    }
    await button('File').click();
    await page.getByRole('menuitem', { name: 'Import from Desmos' }).click();
    await dialog('Import from Desmos').waitFor();
    await page.keyboard.press('Escape');
    await settled();
    assert.equal(await focused(), 'File');
  });
  await check('every shortcut can be scrolled to in the shortcuts dialog', async () => {
    await open();
    await page.keyboard.press(`${K.mod}+/`);
    await dialog('Keyboard shortcuts').waitFor();
    const box = page.getByRole('group', { name: 'Shortcuts' });
    assert.equal(await box.evaluate(b => b.scrollWidth > b.clientWidth), false, 'nothing spills sideways');
    await page.keyboard.press('End');
    await page.waitForFunction(() => { const b = document.querySelector('[aria-label="Shortcuts"]'); return b.scrollTop > 0 && b.scrollTop + b.clientHeight >= b.scrollHeight - 2; });
    // The palette does not stack on top, and the same key closes it.
    await page.keyboard.press(`${K.mod}+k`);
    assert.equal(await page.getByRole('dialog').count(), 1);
    await page.keyboard.press(`${K.mod}+/`);
    await dialog('Keyboard shortcuts').waitFor({ state: 'hidden' });
  });
  await check('dialogs and menus fit a short window', async () => {
    await open('', { viewport: { width: 1000, height: 300 } });
    for (const [menu, item] of [['File', 'Import from Desmos'], ['Export', 'Embed on a website'], ['Export', 'Export animation']]) {
      await button(menu).click();
      const list = await page.getByRole('menu').boundingBox();
      assert.ok(list.y + list.height <= 300, `${menu} menu ends at ${list.y + list.height}`);
      await page.getByRole('menuitem', { name: item }).click();
      const box = await page.getByRole('dialog').boundingBox();
      assert.ok(box.y + box.height <= 300, `${item} ends at ${box.y + box.height}`);
      const last = page.getByRole('dialog').getByRole('button').last();
      await last.scrollIntoViewIfNeeded();
      const end = await last.boundingBox();
      assert.ok(end.y + end.height <= 300, `${item} buttons`);
      await page.keyboard.press('Escape');
    }
  });
  await check('a function goes to the row the keyboard is in, or a new one after it', async () => {
    await open('', { rows: ['y=x', { id: 'n', kind: 'note', text: '' }, 'y=3'] });
    await edit('r0');
    await page.locator('[data-row="n"] textarea').first().click();
    await page.keyboard.type('hello');
    await page.keyboard.press(`${K.mod}+k`);
    await page.keyboard.type('ln');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.__locus.useGraph.getState().rows.length === 4);
    await page.waitForTimeout(250);
    await page.keyboard.type('2');
    const rows = await latex();
    assert.equal(rows[0], 'y=x'); assert.equal(rows[1], 'note'); assert.equal(rows[3], 'y=3');
    assert.match(rows[2], /ln.*2/);
    await edit('r0');
    await page.keyboard.press(`${K.mod}+k`);
    await page.locator('[data-function]').first().waitFor();
    assert.ok(await page.locator('[data-function]').count() > 60, 'the whole catalog is there');
    await page.keyboard.type('std dev');
    assert.match(await page.locator('[data-function]').first().textContent(), /std/i);
    await page.keyboard.press(`${K.mod}+a`);
    await page.keyboard.type('sqrt');
    await page.keyboard.press('Enter');
    await settled();
    assert.match((await latex())[0], /^y=x.*sqrt/);
  });
  await check('undo works while the settings are open, and the settings shortcut closes them', async () => {
    await open('', { rows: ['y=x'] });
    await edit('r0');
    await page.keyboard.press(`${K.app}+g`);
    await dialog('Graph settings').waitFor();
    await page.getByLabel('Minor gridlines').click();
    const minor = () => state(s => s.settings.minorGrid);
    const now = await minor();
    await page.keyboard.press(`${K.mod}+z`);
    assert.equal(await minor(), !now);
    await page.getByLabel('Grid', { exact: true }).click();
    assert.ok(await page.getByLabel('Minor gridlines').isDisabled());
    // Reset keeps the keyboard, though there is nothing left to reset.
    await button('Reset').focus();
    await page.keyboard.press('Enter');
    assert.equal(await page.evaluate(() => document.activeElement.textContent), 'Reset');
    await page.keyboard.press(`${K.app}+g`);
    await dialog('Graph settings').waitFor({ state: 'hidden' });
    await settled();
    assert.equal(await focused(), 'r0');
  });
  await check('a number typed over a bound replaces it, and a mistake is explained', async () => {
    await open();
    await button('Graph settings').click();
    const y = page.getByLabel('yMin', { exact: true });
    await page.getByLabel('xMax', { exact: true }).focus();
    await page.keyboard.press('Tab');
    await page.keyboard.type('-3');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.__locus.useGraph.getState().view.yMin === -3);
    assert.equal(await focused(), 'yMin', 'Enter keeps the field');
    // Escape gives up the draft first, then the settings.
    await page.keyboard.type('99');
    await page.keyboard.press('Escape');
    assert.equal(await y.inputValue(), '−3');
    assert.ok(await dialog('Graph settings').isVisible());
    await page.keyboard.type('50');
    await page.keyboard.press('Enter');
    const alert = dialog('Graph settings').getByRole('alert');
    assert.equal(await alert.textContent(), 'yMin must be less than yMax.');
    await page.getByLabel('xMin', { exact: true }).fill('-4');
    assert.equal(await alert.count(), 0, 'another edit clears it');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.__locus.useGraph.getState().view.xMin === -4);
    await page.getByLabel('Log x-axis').click();
    await page.getByLabel('xMin', { exact: true }).fill('0');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => /above 0/.test(document.querySelector('.locus-popover [role=alert]')?.textContent ?? ''));
    await page.getByLabel('Log x-axis').click();
    await page.getByLabel('x-axis tick step').fill('0.0001');
    assert.match(await dialog('Graph settings').getByRole('status').textContent(), /too small/);
    await page.keyboard.press('Escape');
    await dialog('Graph settings').waitFor({ state: 'hidden' });
  });
  await check('one log axis leaves the view alone when the aspect lock is toggled, and keeps the polar grid', async () => {
    await open('', { settings: { polarGrid: true } });
    await button('Graph settings').click();
    await page.getByLabel('Log x-axis').click();
    const lock = page.getByLabel('Lock aspect ratio');
    assert.ok(await lock.isDisabled());
    await page.getByLabel('Log x-axis').click();
    assert.equal(await state(s => s.settings.polarGrid), true);
    assert.ok(await lock.isEnabled());
  });
  await check('a message never moves the toolbar, and shows while presenting', async () => {
    await open('', { viewport: { width: 900, height: 700 } });
    const at = () => page.evaluate(() => [...document.querySelectorAll('header button, header input')].map(b => { const r = b.getBoundingClientRect(); return [r.x, r.y].map(Math.round).join(); }).join(' '));
    const before = await at();
    await page.evaluate(async () => {
      const path = performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === '/src/lib/notice.ts');
      window.say = (await import(path)).postNotice;
      window.say('Desmos JSON saved. Left out: a picture with an unusable address, two matrix grids, one nested folder. '.repeat(3));
    });
    const toast = page.locator('[data-toast]');
    await toast.waitFor();
    assert.equal(await at(), before);
    const box = await toast.boundingBox(), zoom = await page.locator('.plot-controls').boundingBox();
    assert.ok(box.x + box.width <= zoom.x, 'clear of the zoom buttons');
    await button('Dismiss message').click();
    assert.equal(await toast.count(), 0);
    await button('Present').click();
    await page.evaluate(() => window.say('Hello'));
    assert.ok(await toast.isVisible());
  });
  await check('presenting gives the graph the keyboard and gives it back', async () => {
    await open('', { rows: ['y=x', 'y=2'] });
    await edit('r1');
    await page.keyboard.press(`${K.app}+p`);
    await page.waitForFunction(() => document.activeElement?.closest('[data-plot]'));
    const exit = await page.locator('[data-present-exit]').boundingBox(), zoom = await page.locator('.plot-controls').boundingBox();
    assert.ok(exit.x + exit.width < zoom.x, 'the exit button is clear of the zoom buttons');
    // Nothing hidden can be reached.
    for (const key of ['Backspace', 'Control+Shift+d', `${K.app}+g`, `${K.mod}+k`]) await page.keyboard.press(key);
    assert.deepEqual(await latex(), ['y=x', 'y=2']);
    assert.equal(await page.getByRole('dialog').count(), 0);
    await page.keyboard.press('Escape');
    await settled();
    assert.equal(await focused(), 'r1');
    await page.keyboard.type('5');
    assert.deepEqual(await latex(), ['y=x', 'y=25']);
  });
  await check('switching to 3D keeps the keyboard on the graph', async () => {
    await open('', { rows: ['y=x'] });
    await page.keyboard.press(`${K.app}+j`);
    await page.keyboard.press(`${K.app}+3`);
    await page.waitForFunction(() => window.__locus.useGraph.getState().mode === '3d' && document.activeElement?.closest('[data-plot]'));
  });
  await check('a menu used with the mouse leaves no ring and no tooltip', async () => {
    await open('', { rows: ['y=x'] });
    await button('Export').click();
    await page.mouse.move(400, 400);
    await page.mouse.click(400, 400);
    await page.getByRole('menu').waitFor({ state: 'hidden' });
    await page.waitForTimeout(500);
    assert.equal(await page.getByRole('tooltip').count(), 0);
    assert.equal(await button('Export').evaluate(b => getComputedStyle(b).outlineStyle), 'none');
  });
  await check('the title: a starting name is replaced, Enter leaves, and an empty one says what it is', async () => {
    await open();
    const title = page.getByRole('textbox', { name: 'Graph title' });
    await title.click();
    await settled();
    await page.keyboard.type('Lesson 1');
    assert.equal(await title.inputValue(), 'Lesson 1');
    await page.keyboard.press('Enter');
    assert.notEqual(await focused(), 'Graph title');
    await title.fill('');
    assert.equal(await title.getAttribute('placeholder'), 'Untitled graph');
  });
  await check('the last undo keeps the keyboard on its button', async () => {
    await open('', { rows: ['y=x'] });
    await page.getByRole('radio', { name: '2D' }).focus();
    await page.evaluate(() => window.__locus.useGraph.getState().setTitle('T'));
    await button('Undo').focus();
    await page.keyboard.press('Enter');
    assert.equal(await state(s => s.past.length), 0);
    assert.equal(await focused(), 'Undo');
  });
  await check('the keypad buttons hand the keyboard to each other and cover no row', async () => {
    await open('', { rows: Array.from({ length: 30 }, (_, i) => `y=${i}x`) });
    const show = await button('Show keypad').boundingBox(), list = await page.locator('.expression-scroll').boundingBox();
    assert.ok(show.y >= list.y + list.height, 'below the list');
    await button('Show keypad').focus();
    await page.keyboard.press('Enter');
    assert.equal(await focused(), 'Hide keypad');
    await page.keyboard.press('Enter');
    await settled();
    assert.equal(await focused(), 'Show keypad');
    await edit('r2');
    await button('Show keypad').click();
    assert.equal(await focused(), 'r2', 'a click leaves the caret where it was');
  });
  await check('the animation dialog says what a fast, long clip comes to', async () => {
    await open('', { rows: ['a=1'] });
    await button('Export').click();
    await page.getByRole('menuitem', { name: 'Export animation' }).click();
    const fps = page.getByLabel('Frames per second'), seconds = page.getByLabel('Seconds');
    await fps.fill('');
    assert.equal(await fps.inputValue(), '', 'an emptied field stays empty while typing');
    await page.keyboard.type('60');
    assert.equal(await fps.inputValue(), '60');
    await seconds.fill('30');
    assert.match(await page.locator('[data-clip]').textContent(), /900 frames: 15 s at 60.*at most 900/);
    await seconds.fill('99');
    await seconds.blur();
    assert.equal(await seconds.inputValue(), '30');
  });
  await check('an unknown example says so', async () => {
    await open('&example=nope');
    await page.getByRole('alert').filter({ hasText: 'no example called “nope”' }).waitFor();
  });
  await check('a saved theme is on the page before the app runs', async () => {
    await open();
    await page.evaluate(() => localStorage.setItem('locus:theme', 'dark'));
    await page.route('**/src/main.tsx*', () => {}); // never arrives
    await page.reload({ waitUntil: 'commit' });
    await page.waitForFunction(() => document.documentElement.dataset.theme === 'dark');
  });
  await check('an engine that cannot be downloaded can be retried', async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    page = await context.newPage();
    page.setDefaultTimeout(20_000);
    if (process.env.LOCUS_URL) await page.routeWebSocket(new RegExp(new URL(url).host), () => {});
    let blocked = true, fail;
    const failing = new Promise(resolve => { fail = resolve; });
    const wasm = /locus_wasm_bg[^?]*\.wasm$/;
    await context.route(wasm, async route => { if (!blocked) return route.continue(); await failing; await route.abort().catch(() => {}); });
    await page.goto(`${url}/?perf`, { timeout: 60_000, waitUntil: "commit" });
    await page.locator('[data-slow="loading"]').waitFor();
    fail();
    const banner = page.getByRole('alert').filter({ hasText: 'could not be loaded' });
    await banner.waitFor({ timeout: 20_000 });
    blocked = false;
    await button('Retry').click();
    await banner.waitFor({ state: 'hidden' });
    await page.waitForFunction(() => window.__locus.useScene.getState().result && !window.__locus.useScene.getState().failure);
  });
  if (!only) assert.deepEqual(errors, []);
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) { console.error(`\n${failures.length} shell check(s) failed`); process.exit(1); }
console.log(`\nAll ${checks} shell checks passed.`);
process.exit(0);
