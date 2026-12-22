import assert from 'node:assert/strict';
import { chromium, devices } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:1420';
const browser = await chromium.launch();

async function open(device) {
  const page = await browser.newPage(device);
  page.setDefaultTimeout(8000);
  await page.goto(`${url}/?perf`);
  await page.locator('[data-math-editor]').first().waitFor();
  return page;
}

async function drag(cdp, from, to) {
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: from });
  for (let step = 1; step <= 4; step++) {
    const touchPoints = from.map(({ x, y, id }, i) => ({
      x: x + (to[i].x - x) * step / 4,
      y: y + (to[i].y - y) * step / 4,
      id,
    }));
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints });
  }
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}

const button = (page, name) => page.getByRole('button', { name, exact: true });
const measure = (page, selector) => page.locator(selector).boundingBox();
// Taps reach the page as a click generated after the touch ends, so wait for the tray to settle in
// the expected state (up to the page timeout) rather than reading it the instant tap() returns.
const trayIs = (page, size) => page.locator(`.locus-layout[data-tray="${size}"]`).waitFor();
// The same reasoning for any other effect of a tap: retry the unchanged assertion until it holds or the timeout passes.
async function eventually(check, timeout = 8000) {
  const deadline = Date.now() + timeout;
  for (;;) {
    try { return await check(); } catch (error) {
      if (Date.now() > deadline) throw error;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
  }
}
const graphState = (page, key) => page.evaluate(key => window.__locus.useGraph.getState()[key], key);

try {
  const portrait = await open(devices['iPhone SE']);
  const errors = [];
  portrait.on('pageerror', error => errors.push(String(error)));
  const cdp = await portrait.context().newCDPSession(portrait);
  const panel = portrait.locator('#expression-panel');
  const handle = button(portrait, 'Expressions');
  const initialPlot = await measure(portrait, '[data-plot]');
  await trayIs(portrait, 'split');
  assert.equal(initialPlot.width, 320);
  assert.ok(initialPlot.y < (await measure(portrait, 'aside')).y);

  const box = await handle.boundingBox();
  const start = { x: box.x + 35, y: box.y + box.height / 2 };
  await drag(cdp, [start], [{ x: start.x, y: start.y - 64 }]);
  await trayIs(portrait, 'expanded');
  assert.ok((await measure(portrait, '[data-plot]')).height < initialPlot.height);
  await handle.tap();
  await trayIs(portrait, 'collapsed');
  assert.equal(await panel.isVisible(), false);
  assert.ok((await measure(portrait, '[data-plot]')).height > initialPlot.height);
  await handle.tap();
  await trayIs(portrait, 'split');

  await button(portrait, 'Add expression').tap();
  const keypad = portrait.locator('.graph-keypad');
  await keypad.waitFor();
  assert.equal(await portrait.locator('textarea:focus').getAttribute('inputmode'), 'none');
  for (const key of ['y', '=', 'x', 'Square']) await button(keypad, key).tap();
  const expression = portrait.locator('[data-math-editor]').last();
  assert.equal(await expression.getAttribute('data-latex'), 'y=x^{2}');
  const waitForLatex = (latex) => portrait.waitForFunction(latex =>
    [...document.querySelectorAll('[data-math-editor]')].at(-1)?.dataset.latex === latex, latex);
  // Keys pressed within 600 ms undo together; on a slow machine they are several steps, so go all the way.
  const steps = async (name, latex) => {
    for (let i = 0; i < 4 && await expression.getAttribute('data-latex') !== latex; i++) {
      const before = await expression.getAttribute('data-latex');
      await button(portrait, name).tap();
      await eventually(async () => assert.notEqual(await expression.getAttribute('data-latex'), before));
    }
    await waitForLatex(latex);
  };
  await steps('Undo', '');
  await steps('Redo', 'y=x^{2}');

  // The system keyboard switch lets the OS keyboard (and input methods) come up beside the keypad.
  const inputMode = () => portrait.locator('textarea:focus').getAttribute('inputmode');
  await portrait.locator('.math-field').last().tap();
  await button(keypad, 'System keyboard').tap();
  await eventually(async () => assert.equal(await inputMode(), ''));
  await portrait.locator('.math-field').first().tap();
  await eventually(async () => assert.equal(await inputMode(), ''));
  await button(keypad, 'System keyboard').tap();
  await eventually(async () => assert.equal(await inputMode(), 'none'));
  await portrait.locator('.math-field').last().tap();
  await eventually(async () => assert.equal(await inputMode(), 'none'));

  await button(keypad, 'New expression').tap();
  await button(keypad, 'Functions').tap();
  await button(keypad, 'sin').tap();
  await eventually(async () => assert.match(await expression.getAttribute('data-latex'), /\\sin/));
  await button(keypad, 'Done').tap();
  await keypad.waitFor({ state: 'hidden' });

  await button(portrait, 'Add an expression, note, folder, table, image or ticker').tap();
  await portrait.getByRole('menuitem', { name: 'Ticker', exact: true }).tap();
  await portrait.locator('.math-field').first().tap();
  await button(keypad, 'x').tap();
  await eventually(async () => assert.equal((await graphState(portrait, 'settings')).ticker, 'x'));
  assert.match(await expression.getAttribute('data-latex'), /\\sin/);
  await button(portrait, 'Hide keypad').tap();
  await keypad.waitFor({ state: 'hidden' });

  await portrait.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await portrait.evaluate(() => navigator.clipboard.writeText('2+3'));
  await button(portrait, 'Add expression').tap();
  await keypad.waitFor();
  await button(keypad, 'Paste LaTeX').tap();
  await waitForLatex('2+3');
  const pasteTarget = (await graphState(portrait, 'rows')).find(row => row.latex === '2+3').id;
  await portrait.evaluate(() => {
    const clipboard = navigator.clipboard;
    Object.defineProperty(clipboard, 'readText', {
      configurable: true,
      value: () => new Promise(resolve => { window.finishAuditPaste = resolve; }),
    });
  });
  await button(keypad, 'Paste LaTeX').tap();
  await portrait.waitForFunction(() => typeof window.finishAuditPaste === 'function');
  await button(portrait, 'Add expression').tap();
  await portrait.evaluate(() => {
    window.finishAuditPaste('8675309');
    delete navigator.clipboard.readText;
  });
  await portrait.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve)));
  const pastedRows = await graphState(portrait, 'rows');
  assert.deepEqual(pastedRows.filter(row => row.latex?.includes('8675309')).map(row => row.id), [pasteTarget]);
  await portrait.getByRole('textbox', { name: 'Graph title', exact: true }).tap();
  await keypad.waitFor({ state: 'hidden' });

  await button(portrait, 'Graph settings').tap();
  const settings = portrait.locator('.locus-popover');
  const settingsBox = await settings.boundingBox();
  assert.ok(settingsBox.x >= 0 && settingsBox.x + settingsBox.width <= 320);
  await settings.getByRole('checkbox', { name: 'Grid', exact: true }).tap();
  await eventually(async () => assert.equal((await graphState(portrait, 'settings')).grid, false));
  await portrait.keyboard.press('Escape');

  const plotBox = await measure(portrait, '[data-plot]');
  const y = plotBox.y + plotBox.height / 2;
  const beforePan = await graphState(portrait, 'view');
  await drag(cdp, [{ x: 80, y }], [{ x: 125, y }]);
  const beforePinch = await graphState(portrait, 'view');
  assert.notEqual(beforePinch.xMin, beforePan.xMin);
  await drag(cdp, [{ x: 110, y, id: 1 }, { x: 200, y, id: 2 }], [{ x: 75, y }, { x: 235, y }]);
  const afterPinch = await graphState(portrait, 'view');
  assert.ok(afterPinch.xMax - afterPinch.xMin < beforePinch.xMax - beforePinch.xMin);
  await portrait.getByRole('radio', { name: '3D', exact: true }).tap();
  // The 3D renderer is a lazily loaded chunk (src/graph/Lazy.tsx): its canvas can arrive after the mode switch.
  await portrait.waitForSelector('[data-plot] canvas');
  const camera = await graphState(portrait, 'camera');
  await drag(cdp, [{ x: 80, y }], [{ x: 135, y: y + 20 }]);
  assert.notDeepEqual(await graphState(portrait, 'camera'), camera);
  assert.deepEqual(errors, []);
  await portrait.close();
  console.log('PASS phone workspace, tray swipes, expression and ticker keypads, history, settings, pan, pinch and orbit');

  const landscape = await open(devices['iPhone 13 landscape']);
  const before = await measure(landscape, '[data-plot]');
  assert.ok((await measure(landscape, 'aside')).x >= before.x + before.width);
  await landscape.locator('.math-field').first().tap();
  await landscape.locator('.graph-keypad').waitFor();
  const landscapePad = await measure(landscape, '.graph-keypad');
  assert.ok(landscapePad.x >= before.x + before.width);
  assert.deepEqual(await measure(landscape, '[data-plot]'), before);
  await button(landscape, 'Expand expression tray').tap();
  await eventually(async () => assert.ok((await measure(landscape, 'aside')).width > landscapePad.width));
  await button(landscape, 'Done').tap();
  await button(landscape, 'Expressions').tap();
  await eventually(async () => assert.ok((await measure(landscape, '[data-plot]')).width > before.width));
  console.log('PASS landscape split, keypad dock and full-width graph');

  // A tap that opens the keypad only places the caret: its click must not press the key that appears under the finger.
  const setRows = (page, latex) => page.evaluate(latex => {
    const { useGraph } = window.__locus, base = useGraph.getState().rows[0];
    document.activeElement?.blur();
    useGraph.setState({ keypad: false, active: null, selection: [], rows: latex.map((latex, i) => ({ ...base, id: `tap${i}`, latex })) });
  }, latex);
  const rowsAre = async page => (await graphState(page, 'rows')).map(row => row.latex);
  const inside = page => page.evaluate(() => {
    const field = document.activeElement.closest('.math-field'), caret = field.querySelector('.mf-caret').getBoundingClientRect();
    const panel = field.closest('.expression-scroll').getBoundingClientRect();
    return caret.top >= panel.top && caret.bottom <= panel.bottom;
  });
  for (const device of ['iPhone SE', 'Pixel 7', 'iPhone SE landscape']) {
    const page = await open(devices[device]);
    const pad = page.locator('.graph-keypad');
    for (const latex of [[''], ['y=x+1', 'y=x', 'x']]) {
      for (let i = 0; i < latex.length; i++) {
        await setRows(page, latex);
        await pad.waitFor({ state: 'hidden' });
        await page.locator('[data-row] .math-field').nth(i).tap();
        await pad.waitFor();
        await page.waitForTimeout(200);
        assert.deepEqual(await rowsAre(page), latex, `${device}: a tap changed the rows`);
      }
    }
    assert.equal(await page.evaluate(() => localStorage.getItem('locus-system-keyboard')), null);
    // Nothing in the tray's or the keypad's bar runs off the screen or over its neighbour.
    const bars = await page.evaluate(() => ['.keypad-toolbar button', '.expression-tray button'].map(bar =>
      [...document.querySelectorAll(bar)].map(b => b.getBoundingClientRect()).map(({ left, right }) => ({ left, right }))));
    for (const bar of bars) bar.forEach((b, i) => assert.ok(b.right <= page.viewportSize().width && (!i || b.left >= bar[i - 1].right - 0.5), `${device}: a bar's buttons overlap`));
    // Suggestions leave the keys free.
    // The function list arrives from the engine after the first focus; what was typed before it shows none.
    await eventually(async () => {
      await setRows(page, ['']);
      await page.locator('[data-row] .math-field').first().tap();
      await button(pad, 'ABC').tap();
      for (const letter of 'si') await button(pad, letter).tap();
      await page.locator('[data-hint=complete]').waitFor({ timeout: 1000 });
    }, 20000);
    await button(pad, 'n').tap();
    await eventually(async () => assert.deepEqual(await rowsAre(page), ['\\sin']));
    await page.close();
  }

  const growing = await open(devices['iPhone SE']);
  const pad = growing.locator('.graph-keypad');
  await setRows(growing, ['1', '2', '3', 'x']);
  await growing.locator('[data-row] .math-field').last().tap();
  for (const key of ['÷', '2', '÷', '3']) await button(pad, key).tap();
  await eventually(async () => assert.ok(await inside(growing), 'the denominator is out of view'));
  await growing.setViewportSize({ width: 568, height: 320 });
  await eventually(async () => assert.ok(await inside(growing), 'turning the phone hid the caret'));
  // Holding Delete empties the row and stops there.
  await setRows(growing, ['', 'abcdefgh']);
  await growing.setViewportSize({ width: 320, height: 568 });
  await growing.locator('[data-row] .math-field').last().tap();
  const erase = await button(pad, 'Delete').boundingBox();
  const touches = await growing.context().newCDPSession(growing);
  await touches.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: erase.x + erase.width / 2, y: erase.y + erase.height / 2 }] });
  await growing.waitForTimeout(1800);
  await touches.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  assert.deepEqual(await rowsAre(growing), ['', '']);
  // Enter in a cell goes down, as a keyboard's does.
  await growing.evaluate(() => {
    const { useGraph } = window.__locus, base = useGraph.getState().rows[0];
    useGraph.setState({ rows: [{ ...base, latex: '', matrix: { rows: 2, cols: 2, cells: [['1', '2'], ['3', '4']] } }] });
  });
  await growing.locator('[data-matrix] [data-cell="0:1"]').tap();
  await button(pad, 'New expression').tap();
  await eventually(async () => assert.equal(await growing.evaluate(() => document.activeElement.closest('[data-cell]')?.dataset.cell), '1:1'));
  assert.equal((await graphState(growing, 'rows')).length, 1);
  await growing.close();

  const tablet = await open(devices['iPad Mini']);
  assert.equal(await tablet.locator('.expression-delete').first().evaluate(el => getComputedStyle(el).opacity), '1');
  assert.ok((await button(tablet, 'Zoom in').boundingBox()).width >= 44);
  await tablet.close();
  console.log('PASS keypad-opening taps, bars, suggestions, growing rows, rotation, held Delete, Enter in cells and tablet targets');
} finally {
  await browser.close();
}
