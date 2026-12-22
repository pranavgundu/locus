// Real controls and real workers. Run with a Vite server via LOCUS_URL, or let
// this script start its own isolated development server on port 5197.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdir, readFile } from 'node:fs/promises';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5197';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5197', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
page.setDefaultTimeout(15_000);
const errors = [], failures = [];
let checks = 0;
page.on('pageerror', error => errors.push(String(error)));
const fixture = async (rows, extra = {}) => {
  await page.keyboard.press('Escape');
  await page.evaluate(async ({ rows, extra }) => {
    const { useGraph, model } = window.__audit;
    useGraph.setState({ title: 'Interaction audit', mode: '2d', settings: { ...model.DEFAULT_SETTINGS, lockAspect: false },
      view: { xMin: -1, xMax: 1, yMin: -2, yMax: 2 }, camera: model.DEFAULT_CAMERA,
      rows: rows.map(r => r.kind && r.kind !== 'expression' ? r : model.expression(r.latex ?? '', 'oxblood', r)),
      selection: [], focus: null, active: null, past: [], future: [], lastEdit: null, keypad: false, ...extra });
  }, { rows, extra });
  await page.waitForFunction(() => {
    const { useScene, useGraph, buildDocument } = window.__audit;
    return !useScene.getState().busy && JSON.stringify(useScene.getState().result?.doc.expressions) === JSON.stringify(buildDocument(useGraph.getState().rows).expressions);
  });
};
const connect = () => page.evaluate(async () => {
  const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(url => new URL(url).pathname === name) || name;
  const [{ useGraph }, { useScene }, model, { buildDocument }] = await Promise.all([
    import(loaded('/src/state/store.ts')), import(loaded('/src/engine/scene.ts')), import(loaded('/src/state/model.ts')), import(loaded('/src/engine/document.ts')),
  ]);
  window.__audit = { useGraph, useScene, model, buildDocument };
});
const state = () => page.evaluate(() => {
  const { rows, settings, past, future, view } = window.__audit.useGraph.getState();
  return { rows, settings, past: past.length, future: future.length, view };
});
const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) {
    failures.push({ name, error: String(error) }); console.error(`FAIL ${name}: ${error}`);
    await mkdir('/tmp/locus-interaction-failures', { recursive: true });
    await page.screenshot({ path: `/tmp/locus-interaction-failures/${failures.length}.png` }).catch(() => {});
  }
};
const a = (extra = {}) => ({ id: 'a', latex: 'a=1', slider: { min: 1, max: 10, step: 1 }, ...extra });
const sum = { id: 'sum', latex: String.raw`\sum_{n=1}^{a}\frac{x^{n}}{n}\cdot\left(-1\right)^{\left(n+1\right)}` };

try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  await page.goto(url, { timeout: 60_000 });
  await page.waitForSelector('[data-math-editor]');
  await connect();

  await check('slider keyboard steps stay relative to a fractional minimum', async () => {
    await fixture([a({ latex: 'a=0.5', slider: { min: 0.5, max: 5, step: 1 } })]);
    const slider = page.getByRole('slider', { name: 'Slider a' });
    await slider.focus();
    for (const [key, value] of [['ArrowRight', 1.5], ['ArrowRight', 2.5], ['ArrowLeft', 1.5], ['Home', 0.5]]) {
      await page.keyboard.press(key);
      assert.equal(await slider.getAttribute('aria-valuenow'), String(value));
    }
  });
  await check('a drop over the plot leaves the expression in its folder', async () => {
    await fixture([{ id: 'f', kind: 'folder', title: 'F', collapsed: false, hidden: false },
      a({ folder: 'f' }), { id: 'b', latex: 'y=x' }]);
    const from = await page.locator('[data-row="a"] .expression-gutter').boundingBox();
    await page.mouse.move(from.x + from.width / 2, from.y + 12);
    await page.mouse.down();
    await page.mouse.move(900, 600, { steps: 10 });
    await page.mouse.up();
    assert.deepEqual((await state()).rows.map(r => [r.id, r.folder]), [['f', undefined], ['a', 'f'], ['b', undefined]]);
  });
  await check('Zoom fit includes offscreen negative y coordinates on a log x graph', async () => {
    await fixture([{ id: 'low', latex: '(1,-200000)' }, { id: 'high', latex: '(10,2)' }]);
    await page.evaluate(() => window.__audit.useGraph.getState().setSettings({ xLog: true }));
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.rows.get('high')?.graph?.points[0]?.x === 1);
    await page.getByRole('button', { name: 'Zoom fit', exact: true }).click();
    const { view } = await state();
    assert.ok(view.yMin <= -200000 && view.yMax >= 2 && view.xMin <= 0 && view.xMax >= 1);
  });
  await check('step label is fixed; only the numeric step is edited and can be undone', async () => {
    await fixture([a()]);
    await page.getByRole('button', { name: /^Slider step:/ }).click();
    const input = page.getByRole('textbox', { name: 'Slider step', exact: true });
    assert.equal(await input.inputValue(), '1');
    await input.fill('2'); await input.press('Enter');
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].slider.step === 2);
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.equal((await state()).rows[0].slider.step, 1);
    await page.getByRole('button', { name: 'Redo', exact: true }).click();
    assert.equal((await state()).rows[0].slider.step, 2);
  });

  for (const [label, invalid] of [['Slider minimum', '20'], ['Slider maximum', '-1'], ['Slider step', '-1'], ['Slider step', 'Infinity']]) {
    await check(`${label} rejects ${invalid} without breaking the slider`, async () => {
      await fixture([a()]);
      await page.getByRole('button', { name: new RegExp(`^${label}:`) }).click();
      const input = page.getByRole('textbox', { name: label, exact: true });
      await input.fill(invalid); await input.press('Enter');
      assert.deepEqual((await state()).rows[0].slider, { min: 1, max: 10, step: 1 });
      assert.equal((await state()).past, 0);
    });
  }
  await check('bound editing preserves full precision on focus/blur and Escape cancels', async () => {
    await fixture([a({ slider: { min: 0.123456789, max: 10, step: 0.000001 } })]);
    await page.getByRole('button', { name: /^Slider minimum:/ }).click();
    const input = page.getByRole('textbox', { name: 'Slider minimum', exact: true });
    assert.equal(await input.inputValue(), '0.123456789');
    await input.press('Enter');
    assert.equal((await state()).rows[0].slider.min, 0.123456789);
    assert.equal((await state()).past, 0);
    await page.getByRole('button', { name: /^Slider minimum:/ }).click();
    await input.fill('-5'); await input.press('Escape');
    assert.equal((await state()).rows[0].slider.min, 0.123456789);
  });

  for (const step of [1, 0]) await check(`Play publishes changing sum geometry while running, step=${step}`, async () => {
    await fixture([a({ slider: { min: 1, max: 10, step } }), sum]);
    await page.getByRole('button', { name: /^Play/ }).click();
    await page.waitForFunction(() => {
      const result = window.__audit.useScene.getState().result;
      const source = result?.doc.expressions.find(e => e.id === 'a')?.source;
      return Number(source?.split('=')[1]) >= 2 && result?.rows.get('sum')?.graph?.segments.flat().length > 0;
    }, null, { timeout: 12_000 });
    const sample = await page.evaluate(() => {
      const result = window.__audit.useScene.getState().result;
      const a = Number(result.doc.expressions.find(e => e.id === 'a').source.split('=')[1]);
      const points = result.rows.get('sum').graph.segments.flat();
      const p = points.reduce((best, p) => Math.abs(p.x - 0.5) < Math.abs(best.x - 0.5) ? p : best);
      return { a, p, playing: window.__audit.useGraph.getState().rows[0].playing };
    });
    assert.equal(sample.playing, true);
    let expected = 0;
    for (let n = 1; n <= Math.floor(sample.a); n++) expected += sample.p.x ** n / n * (-1) ** (n + 1);
    assert.ok(Math.abs(sample.p.y - expected) < 1e-8);
    await page.getByRole('button', { name: /^Pause/ }).click();
    assert.equal((await state()).rows[0].playing, false);
  });
  await check('expensive animated sums keep publishing while newer slider frames arrive', async () => {
    await fixture([a({ latex: 'a=100', slider: { min: 100, max: 110, step: 0 } }), sum]);
    await page.getByRole('button', { name: /^Play/ }).click();
    try {
      await page.waitForFunction(() => {
        const result = window.__audit.useScene.getState().result;
        const a = Number(result?.doc.expressions.find(e => e.id === 'a')?.source.split('=')[1]);
        return a >= 101 && window.__audit.useGraph.getState().rows[0].playing;
      }, null, { timeout: 12_000 });
    } finally { await page.getByRole('button', { name: /^Pause/ }).click(); }
  });

  await check('keyboard input, Enter insertion, empty Backspace deletion and toolbar history', async () => {
    await fixture([{ id: 'blank', latex: '' }]);
    await page.locator('[data-math-editor]').click();
    await page.keyboard.type('y=x^2');
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].latex.includes('2'));
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows.length === 2);
    await page.keyboard.press('Backspace');
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows.length === 1);
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.equal((await state()).rows.length, 2);
  });

  await check('settings apply, undo and redo from actual controls', async () => {
    await fixture([{ id: 'g', latex: 'y=x' }]);
    await page.getByRole('button', { name: 'Graph settings', exact: true }).click();
    await page.getByRole('checkbox', { name: 'Grid', exact: true }).click();
    assert.equal((await state()).settings.grid, false);
    await page.getByRole('radio', { name: 'Degrees', exact: true }).click();
    assert.equal((await state()).settings.angleMode, 'degrees');
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.equal((await state()).settings.angleMode, 'radians');
    await page.getByRole('button', { name: 'Redo', exact: true }).click();
    assert.equal((await state()).settings.angleMode, 'degrees');
  });

  await check('keypad opens, types into the active editor and closes', async () => {
    await fixture([{ id: 'g', latex: '' }]);
    await page.locator('[data-math-editor]').click();
    await page.getByRole('button', { name: 'Show keypad', exact: true }).click();
    await page.getByRole('button', { name: '7', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].latex === '7');
    await page.getByRole('button', { name: 'Hide keypad', exact: true }).click();
    assert.equal(await page.getByRole('button', { name: 'Show keypad', exact: true }).count(), 1);
  });

  await check('a broken expression does not prevent a working neighbor from drawing', async () => {
    await fixture([{ id: 'bad', latex: String.raw`\sqrt[` }, { id: 'good', latex: 'y=x^2' }]);
    const result = await page.evaluate(() => [...window.__audit.useScene.getState().result.rows.values()].map(r => ({ id: r.id, error: r.error, count: r.graph?.segments.flat().length ?? 0 })));
    assert.ok(result.find(r => r.id === 'bad').error);
    assert.ok(result.find(r => r.id === 'good').count > 10);
  });

  await check('focus and blur of a rounded viewport bound do not change its exact value', async () => {
    const view = { xMin: -0.123456789, xMax: 2, yMin: -1, yMax: 1 };
    await fixture([{ id: 'g', latex: 'y=x' }], { view });
    await page.getByRole('button', { name: 'Graph settings', exact: true }).click();
    await page.getByLabel('xMin', { exact: true }).focus();
    assert.equal(Number((await page.getByLabel('xMin', { exact: true }).inputValue()).replace('−', '-')), view.xMin);
    await page.getByLabel('xMax', { exact: true }).focus();
    assert.deepEqual((await state()).view, view);
    assert.equal((await state()).past, 0);
    await page.keyboard.press('Escape');
  });
  for (const text of ['', 'Infinity', '3']) await check(`invalid viewport bound ${JSON.stringify(text)} is ignored`, async () => {
    await fixture([{ id: 'g', latex: 'y=x' }]);
    const before = (await state()).view;
    await page.getByRole('button', { name: 'Graph settings', exact: true }).click();
    await page.getByLabel('xMin', { exact: true }).fill(text);
    await page.getByLabel('xMin', { exact: true }).press('Enter');
    assert.deepEqual((await state()).view, before);
    await page.keyboard.press('Escape');
  });
  await check('folder visibility keeps definitions available to other curves', async () => {
    await fixture([
      { id: 'f', kind: 'folder', title: 'Parameters', collapsed: false, hidden: false },
      a({ folder: 'f', latex: 'a=2' }), { id: 'g', latex: 'y=a*x' },
    ]);
    await page.getByRole('button', { name: 'Hide folder', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.doc.styles.get('a')?.hidden);
    const graph = await page.evaluate(() => window.__audit.useScene.getState().result.rows.get('g').graph);
    assert.ok(graph.segments.flat().length >= 2);
    assert.ok(graph.segments.flat().every(p => Math.abs(p.y - 2 * p.x) < 1e-9));
    await page.getByRole('button', { name: 'Show folder', exact: true }).click();
    assert.equal((await state()).rows[0].hidden, false);
  });
  await check('deleting a folder removes its members and toolbar Undo recovers them', async () => {
    await fixture([
      { id: 'f', kind: 'folder', title: 'Parameters', collapsed: false, hidden: false },
      a({ folder: 'f' }), { id: 'g', latex: 'y=x' },
    ]);
    await page.locator('[data-row="f"]').getByRole('button', { name: /^Delete/ }).click();
    assert.deepEqual((await state()).rows.map(r => r.id), ['g']);
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.deepEqual((await state()).rows.map(r => r.id), ['f', 'a', 'g']);
  });
  await check('a folder dragged onto another folder nests, indents, collapses and hides with it', async () => {
    await fixture([
      { id: 'outer', kind: 'folder', title: 'Outer', collapsed: false, hidden: false },
      { id: 'o1', latex: 'y=x', folder: 'outer' },
      { id: 'inner', kind: 'folder', title: 'Inner', collapsed: false, hidden: false },
      { id: 'i1', latex: 'y=2x', folder: 'inner' },
    ]);
    const box = async id => (await page.locator(`[data-row="${id}"]`).boundingBox());
    const from = await page.locator('[data-row="inner"] .expression-gutter').boundingBox(), to = await box('outer');
    await page.mouse.move(from.x + from.width / 2, from.y + 12);
    await page.mouse.down();
    await page.mouse.move(to.x + 60, to.y + to.height / 2, { steps: 8 });
    await page.mouse.up();
    let rows = (await state()).rows;
    assert.deepEqual(rows.map(r => [r.id, r.folder ?? null]), [['outer', null], ['inner', 'outer'], ['i1', 'inner'], ['o1', 'outer']]);
    // One step of indent per level.
    const pad = id => page.locator(`[data-row="${id}"] > div`).first().evaluate(el => parseFloat(getComputedStyle(el).paddingLeft));
    assert.deepEqual([await pad('outer'), await pad('inner'), await pad('i1')], [0, 12, 24]);
    // Collapsing the outer folder hides both levels from the list; hiding it stops both drawing.
    await page.getByRole('button', { name: 'Collapse folder Outer', exact: true }).click();
    assert.equal(await page.locator('[data-row="i1"]').count(), 0);
    await page.getByRole('button', { name: 'Expand folder Outer', exact: true }).click();
    await page.locator('[data-row="outer"]').getByRole('button', { name: 'Hide folder', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.doc.styles.get('i1')?.hidden);
    // A folder cannot be dropped into its own inner folder.
    const outer = await page.locator('[data-row="outer"] .expression-gutter').boundingBox(), into = await box('inner');
    await page.mouse.move(outer.x + outer.width / 2, outer.y + 12);
    await page.mouse.down();
    await page.mouse.move(into.x + 60, into.y + into.height / 2, { steps: 8 });
    await page.mouse.up();
    rows = (await state()).rows;
    assert.equal(rows.find(r => r.id === 'outer').folder, undefined);
    assert.equal(rows.find(r => r.id === 'inner').folder, 'outer');
  });
  await check('a drag can end a folder, go before it, scroll the list and be called off with Escape', async () => {
    const f = { id: 'f', kind: 'folder', title: 'F', collapsed: false, hidden: false };
    const box = id => page.locator(`[data-row="${id}"]`).boundingBox();
    const drag = async (id, to, part, up = true) => {
      const from = await page.locator(`[data-row="${id}"] .expression-gutter`).boundingBox(), over = await box(to);
      await page.mouse.move(from.x + 12, from.y + 12); await page.mouse.down();
      await page.mouse.move(from.x + 12, over.y + over.height * part, { steps: 8 });
      if (up) await page.mouse.up();
    };
    const order = async () => (await state()).rows.map(r => r.id + (r.folder ? `<${r.folder}` : '')).join(' ');
    const rows = [f, { id: 'p', latex: 'y=x', folder: 'f' }, { id: 'q', latex: 'y=2x' }];
    await fixture(rows); await drag('q', 'p', .8); assert.equal(await order(), 'f p<f q<f');
    await fixture(rows); await drag('q', 'f', .1); assert.equal(await order(), 'q f p<f');
    await fixture([{ ...f, collapsed: true }, ...rows.slice(1)]);
    await drag('q', 'f', .5, false);
    assert.equal(await page.locator('[data-row="f"][data-drop-folder]').count(), 1);
    await page.keyboard.press('Escape'); await page.mouse.up();
    assert.equal(await order(), 'f p<f q');
    assert.equal(await page.locator('.locus-popover').count(), 0);
    await fixture(Array.from({ length: 40 }, (_, i) => ({ id: `r${i}`, latex: `y=x+${i}` })));
    const list = await page.locator('.expression-scroll').boundingBox(), from = await box('r1');
    await page.mouse.move(from.x + 12, from.y + 12); await page.mouse.down();
    await page.mouse.move(from.x + 12, list.y + list.height - 6, { steps: 5 });
    await page.waitForFunction(() => document.querySelector('.expression-scroll').scrollTop > 300);
    await page.mouse.up();
    assert.ok((await state()).rows.findIndex(r => r.id === 'r1') > 12);
  });
  await check('one slider drag is one undo step however long it rests', async () => {
    await fixture([a()]);
    const thumb = await page.getByRole('slider', { name: 'Slider a' }).boundingBox(), y = thumb.y + thumb.height / 2;
    await page.mouse.move(thumb.x + 5, y); await page.mouse.down();
    await page.mouse.move(thumb.x + 60, y, { steps: 3 }); await page.waitForTimeout(750);
    await page.mouse.move(thumb.x + 120, y, { steps: 3 }); await page.mouse.up();
    assert.equal((await state()).past, 1);
  });
  await check('lists of lists show their values, reduce column by column and draw every item', async () => {
    await fixture([
      { id: 'm', latex: 'M=\\left[\\left[1,2\\right],\\left[3,4,5\\right]\\right]' },
      { id: 't', latex: '\\operatorname{total}\\left(M\\right)' },
      { id: 'f', latex: '\\operatorname{flatten}\\left(M\\right)' },
      { id: 'g', latex: 'y=Mx' },
    ]);
    await page.locator('[data-row="m"]').getByText('= [[1, 2], [3, 4, 5]]').waitFor();
    await page.locator('[data-row="t"]').getByText('= [4, 6]').waitFor();
    await page.locator('[data-row="f"]').getByText('= [1, 2, 3, 4, 5]').waitFor();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.rows.get('g')?.graph?.segments.length === 5);
  });
  await check('show-when conditions hide rows and folders, and sliders and actions bring them back', async () => {
    await fixture([
      { id: 's', latex: 's=0', slider: { min: 0, max: 1, step: 1 } },
      { id: 'flip', latex: 's\\to1-s' },
      { id: 'f', kind: 'folder', title: 'Answers', collapsed: false, hidden: false, showWhen: 's=1' },
      { id: 'in', latex: 'y=2x', folder: 'f' },
      { id: 'own', latex: 'y=-x', showWhen: 's<1' },
    ]);
    const drawn = id => page.evaluate(id => { const r = window.__audit.useScene.getState().result; return !!r && !r.doc.styles.get(id)?.hidden; }, id);
    const settled = () => page.waitForFunction(() => !window.__audit.useScene.getState().busy && window.__audit.useScene.getState().result);
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.doc.styles.get('in')?.hidden === true);
    assert.equal(await drawn('own'), true);
    await page.locator('[data-row="f"]').getByText('False now, so hidden.').waitFor();
    // The action flips s: the folder's row appears and the other disappears.
    await page.locator('[data-row="flip"]').getByRole('button', { name: 'Run' }).click();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.doc.styles.get('in')?.hidden === false);
    await settled();
    assert.equal(await drawn('own'), false);
    // Editing the condition shows a typo's error and hides nothing.
    await page.locator('[data-row="f"]').getByRole('textbox', { name: 'Show folder when' }).fill('q=1');
    await page.locator('[data-row="f"]').getByRole('alert').waitFor();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.doc.styles.get('in')?.hidden === false);
  });
  await check('a new folder takes its title and Enter starts expressions inside it', async () => {
    await fixture([{ id: 'g', latex: 'y=x' }]);
    await page.getByRole('button', { name: 'Add an expression, note, folder, table, image or ticker', exact: true }).click();
    await page.getByRole('menuitem', { name: 'Folder', exact: true }).click();
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Folder title');
    await page.keyboard.type('Params');
    await page.keyboard.press('Enter');
    await page.keyboard.type('a=2');
    await page.keyboard.press('Enter');
    await page.keyboard.type('b=3');
    const { rows } = await state();
    const folder = rows.find(r => r.kind === 'folder');
    assert.equal(folder.title, 'Params');
    assert.deepEqual(rows.filter(r => r.folder === folder.id).map(r => r.latex), ['a=2', 'b=3']);
  });
  await check('style controls change ink and dash, hide geometry and undo the hide', async () => {
    await fixture([{ id: 'g', latex: 'y=x' }]);
    await page.locator('[data-row="g"] [title="Style, drag to reorder"]').click();
    await page.getByRole('button', { name: 'Blue', exact: true }).click();
    await page.getByRole('button', { name: 'dotted', exact: true }).click();
    assert.equal((await state()).rows[0].color, 'prussian');
    assert.equal((await state()).rows[0].lineStyle, 'dotted');
    await page.getByRole('button', { name: 'Hide from graph', exact: true }).click();
    assert.equal((await state()).rows[0].hidden, true);
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.equal((await state()).rows[0].hidden, false);
  });
  await check('the keyboard enters row style controls and Escape restores focus', async () => {
    await fixture([{ id: 'g', latex: 'y=x' }]);
    const style = page.getByRole('button', { name: 'Style expression 1', exact: true });
    await style.focus();
    await page.keyboard.press('Enter');
    // Focus lands on the first swatch.
    await page.getByRole('button', { name: 'Blue', exact: true }).waitFor();
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), 'Blue');
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Style expression 1');
  });
  await check('import dialog handles invalid JSON, imports a graph, and Undo restores its viewport', async () => {
    await fixture([{ id: 'g', latex: 'y=x' }]);
    const before = await state();
    await page.getByRole('button', { name: 'File', exact: true }).click();
    await page.getByRole('menuitem', { name: 'Import from Desmos…', exact: true }).click();
    const input = page.getByRole('dialog').getByRole('textbox');
    await input.fill('{invalid');
    await page.getByRole('button', { name: 'Import', exact: true }).click();
    await page.getByText('Paste a link to a Desmos graph (desmos.com/calculator, /3d or /geometry), or the JSON from Calc.getState().', { exact: true }).waitFor();
    await input.fill(JSON.stringify({ title: 'Imported fixture', state: {
      graph: { viewport: { xmin: -2, xmax: 2, ymin: -3, ymax: 3 }, squareAxes: false },
      expressions: { list: [
        { type: 'expression', latex: 'y=x+1' },
        { type: 'expression', latex: 'a=1', slider: { min: String.raw`-\frac{\pi}{2}`, max: '\\pi', step: '0' } },
      ] },
    } }));
    await page.getByRole('button', { name: 'Import', exact: true }).click();
    await page.getByRole('dialog').waitFor({ state: 'hidden' });
    assert.equal((await state()).rows[0].latex, 'y=x+1');
    assert.deepEqual((await state()).rows[1].slider, { min: -Math.PI / 2, max: Math.PI, step: 0 });
    assert.deepEqual((await state()).view, { xMin: -2, xMax: 2, yMin: -3, yMax: 3 });
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.deepEqual((await state()).rows, before.rows);
    assert.deepEqual((await state()).view, before.view);
  });
  await check('canceling a pending Desmos import preserves subsequent edits', async () => {
    await fixture([{ id: 'g', latex: 'y=x' }]);
    const routeUrl = 'https://www.desmos.com/calculator/audit123';
    let resume;
    const reply = new Promise(resolve => { resume = resolve; });
    await page.route(routeUrl, async route => {
      await reply;
      await route.fulfill({
        headers: { 'access-control-allow-origin': '*' },
        json: { title: 'Late graph', state: { expressions: { list: [{ type: 'expression', latex: 'y=x+1' }] } } },
      }).catch(() => {});
    });
    try {
      await page.getByRole('button', { name: 'File', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Import from Desmos…', exact: true }).click();
      await page.getByRole('dialog').getByRole('textbox').fill(routeUrl);
      const sent = page.waitForRequest(routeUrl);
      await page.getByRole('button', { name: 'Import', exact: true }).click();
      await sent;
      const canceled = page.waitForEvent('requestfailed', { predicate: request => request.url() === routeUrl, timeout: 5000 });
      await page.getByRole('button', { name: 'Cancel', exact: true }).click();
      await canceled;
      const title = page.getByRole('textbox', { name: 'Graph title' });
      await title.fill('Edit after cancel');
      resume();
      await page.getByRole('dialog').waitFor({ state: 'hidden' });
      assert.equal(await title.inputValue(), 'Edit after cancel');
      assert.equal((await state()).rows[0].latex, 'y=x');
    } finally {
      resume();
      await page.unroute(routeUrl);
    }
  });
  await check('add expression stays outside a collapsed folder and accepts the first key', async () => {
    await fixture([{ id: 'f', kind: 'folder', title: 'Folder', collapsed: true, hidden: false }]);
    await page.getByRole('button', { name: 'Add expression', exact: true }).click();
    await page.keyboard.type('7');
    const { rows } = await state();
    assert.equal(rows[1].folder, undefined);
    assert.equal(rows[1].latex, '7');
    assert.equal(await page.locator('[data-row]').count(), 2);
  });
  await check('bounds undo and redo restore both the viewport and aspect lock', async () => {
    const settings = await page.evaluate(() => ({ ...window.__audit.model.DEFAULT_SETTINGS }));
    await fixture([{ id: 'g', latex: 'y=x' }], { settings });
    const before = await state();
    await page.getByRole('button', { name: 'Graph settings', exact: true }).click();
    const minimum = page.getByRole('textbox', { name: 'xMin', exact: true });
    await minimum.fill('-30');
    await minimum.press('Enter');
    await page.waitForFunction(() => window.__audit.useGraph.getState().view.xMin === -30);
    await page.keyboard.press('Escape');
    assert.equal((await state()).view.xMin, -30);
    assert.equal((await state()).settings.lockAspect, false);
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.deepEqual((await state()).view, before.view);
    assert.equal((await state()).settings.lockAspect, true);
    await page.getByRole('button', { name: 'Redo', exact: true }).click();
    assert.equal((await state()).view.xMin, -30);
    assert.equal((await state()).settings.lockAspect, false);
  });
  await check('3D and 2D switches finish rendering without losing the document', async () => {
    await fixture([{ id: 'g', latex: 'z=x*y' }]);
    await page.getByRole('radio', { name: '3D', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.mode === '3d' && !window.__audit.useScene.getState().busy);
    assert.equal((await state()).rows[0].latex, 'z=x*y');
    await page.getByRole('radio', { name: '2D', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.mode === '2d' && !window.__audit.useScene.getState().busy);
  });
  await check('a typed complex definition opens its 3D surface and stays callable when hidden', async () => {
    await fixture([{ id: 'complex', latex: '' }]);
    await page.locator('[data-row="complex"] [data-math-editor]').click();
    await page.keyboard.type('f(a+bi)=a^2-b^2');
    await page.keyboard.press('Enter');
    await page.keyboard.type('f(3+4i)');
    const view3d = page.getByRole('button', { name: 'View in 3D', exact: true });
    await view3d.click();
    const graph = page.getByRole('application', { name: /real and imaginary axes/ });
    await graph.waitFor();
    const sample = () => page.evaluate(() => {
      const { useScene, useGraph } = window.__audit;
      const { result } = useScene.getState();
      return {
        missing: result?.rows.get('complex')?.missing,
        triangles: (result?.rows.get('complex')?.graph?.surface_mesh?.positions.length ?? 0) / 9,
        value: result?.rows.get(useGraph.getState().rows[1].id)?.value?.value,
      };
    });
    const shown = await sample();
    assert.deepEqual(shown.missing, []);
    assert.ok(shown.triangles > 0);
    assert.equal(shown.value, -7);
    await page.getByRole('button', { name: 'Style expression 1', exact: true }).click();
    await page.getByRole('button', { name: 'Hide from graph', exact: true }).click();
    await graph.waitFor({ state: 'hidden' });
    const hidden = await sample();
    assert.equal(hidden.triangles, 0);
    assert.equal(hidden.value, -7);
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    await graph.waitFor();
    await page.getByRole('radio', { name: '2D', exact: true }).click();
    await view3d.waitFor();
    assert.equal((await sample()).value, -7);
  });
  for (const [menu, extension] of [['Export image', 'png'], ['Export SVG', 'svg']]) await check(`actual ${extension} download succeeds`, async () => {
    await fixture([{ id: 'g', latex: 'y=x^2' }], { title: 'Export fixture' });
    await page.getByRole('button', { name: 'Export', exact: true }).click();
    const download = page.waitForEvent('download');
    await page.getByRole('menuitem', { name: menu, exact: true }).click();
    const file = await download;
    assert.equal(file.suggestedFilename(), `Export-fixture.${extension}`);
    const content = await readFile(await file.path());
    if (extension === 'png') assert.deepEqual([...content.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
    else assert.equal(await page.evaluate(svg => new DOMParser().parseFromString(svg, 'image/svg+xml').querySelector('parsererror') === null, content.toString()), true);
  });
  await check('action rows update several variables atomically and Undo restores both', async () => {
    await fixture([a(), { id: 'b', latex: 'b=2' }, { id: 'action', latex: String.raw`I=a\to a+1,b\to 2b` }]);
    await page.getByRole('button', { name: 'Run', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].latex === 'a=2');
    assert.equal((await state()).rows[1].latex, 'b=4');
    assert.equal((await state()).past, 1);
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.equal((await state()).rows[0].latex, 'a=1');
    assert.equal((await state()).rows[1].latex, 'b=2');
  });
  await check('an action error goes away when the row is edited', async () => {
    await fixture([a(), { id: 'action', latex: String.raw`missing\to 1` }]);
    await page.getByRole('button', { name: 'Run', exact: true }).click();
    const error = page.locator('[data-row="action"] span.text-accent');
    await error.waitFor();
    await page.evaluate(latex => window.__audit.useGraph.getState().updateRow('action', { latex }), String.raw`a\to 2`);
    await error.waitFor({ state: 'detached' });
  });
  await check('a "Make table" error goes away when the row is edited', async () => {
    await fixture([{ id: 'f', latex: 'f(x)=x^2' }]);
    await page.getByRole('button', { name: 'Make table' }).click();
    await page.getByRole('textbox', { name: 'Table count' }).fill('abc');
    await page.getByRole('button', { name: 'Create', exact: true }).click();
    const error = page.locator('[data-row="f"] span[role="alert"]');
    await error.waitFor();
    await page.evaluate(() => window.__audit.useGraph.getState().updateRow('f', { latex: 'f(x)=x^3' }));
    await error.waitFor({ state: 'detached' });
  });
  await check('"Remove column" shows when the keyboard reaches it', async () => {
    await fixture([{ kind: 'table', id: 't', columns: ['x_1', 'y_1', 'z_1'].map(latex => ({ id: latex, latex, values: ['1'], color: 'ink', hidden: false })) }]);
    await page.mouse.move(1000, 700);
    const remove = page.getByRole('button', { name: 'Remove column' }).first();
    await page.keyboard.press('Shift');
    await remove.focus();
    assert.equal(await remove.evaluate(el => getComputedStyle(el).opacity), '1');
  });
  await check('actions update variables named with Greek letters, such as a list of weights', async () => {
    await fixture([
      { id: 'theta', latex: String.raw`\theta_{c}=\left[1,2\right]` }, { id: 'eta', latex: String.raw`\eta=0.5` },
      { id: 'action', latex: String.raw`T=\theta_{c}\to\theta_{c}-\eta\theta_{c}` },
    ]);
    await page.getByRole('button', { name: 'Run', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].latex !== String.raw`\theta_{c}=\left[1,2\right]`);
    assert.equal((await state()).rows[0].latex, String.raw`\theta_{c}=\left[0.5,1\right]`);
  });
  await check('actions evaluate trigonometry in the selected angle mode', async () => {
    await fixture([a({ latex: 'a=0' }), { id: 'action', latex: String.raw`a\to\sin\left(30\right)` }], { settings: { ...(await state()).settings, angleMode: 'degrees' } });
    await page.getByRole('button', { name: 'Run', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].latex !== 'a=0');
    const expected = await page.evaluate(async () => {
      const { engine } = await import('/src/engine/backend/index.ts');
      return (await engine({ operation: 'evaluate', source: 'sin(30)', context: { angle_mode: 'degrees' } })).value;
    });
    assert.equal(Number((await state()).rows[0].latex.slice(2)), expected);
  });
  await check('overlapping actions use the latest function and list values without rounding', async () => {
    await fixture([
      a({ latex: 'a=0' }), { id: 'l', latex: 'L=[1,2]' }, { id: 'f', latex: 'f(x)=2x' },
    ]);
    await page.evaluate(async () => {
      const { runSource } = await import('/src/engine/actions.ts');
      await Promise.all([runSource('a->a+f(1)/3'), runSource('a->a+1,L->([3,4])')]);
    });
    const { rows, past } = await state();
    assert.equal(Number(rows[0].latex.slice(2)), 2/3 + 1);
    assert.equal(rows[1].latex, String.raw`L=\left[3,4\right]`);
    assert.equal(past, 2);
  });
  await check('numeric fields accept tabs and use the calculator’s real arithmetic', async () => {
    await fixture([a()]);
    for (const [text, want] of [['round(-2.5)', -3], ['(-8)^(1/3)', -2]]) {
      await page.getByRole('button', { name: /^Slider minimum:/ }).click();
      const input = page.getByRole('textbox', { name: 'Slider minimum', exact: true });
      await input.fill(text);
      await input.press('Enter');
      await page.waitForFunction(value => window.__audit.useGraph.getState().rows[0].slider.min === value, want);
    }
    // Single-line text inputs accept tab characters through clipboard paste.
    await page.getByRole('button', { name: /^Slider step:/ }).click();
    const input = page.getByRole('textbox', { name: 'Slider step', exact: true });
    await input.fill('2\t+3');
    await input.press('Enter');
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].slider.step === 5);
  });
  await check('keyboard splitter, range names and 3D point styling are accessible', async () => {
    await fixture([a(), { id: 'p', latex: '(1,2,3)' }]);
    const separator = page.getByRole('separator', { name: 'Resize expression list' });
    await separator.press('Home');
    const initial = Number(await separator.getAttribute('aria-valuenow'));
    await separator.press('ArrowRight');
    assert.equal(Number(await separator.getAttribute('aria-valuenow')), initial + 16);
    await page.getByRole('button', { name: 'Graph settings' }).click();
    assert.equal(await page.getByRole('slider', { name: 'Grid spacing' }).count(), 1);
    assert.equal(await page.getByRole('slider', { name: 'Slider a' }).count(), 1);
    await page.keyboard.press('Escape');
    await page.getByRole('radio', { name: '3D', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useScene.getState().result?.rows.get('p')?.graph?.points3d?.length === 1);
    await page.locator('[data-row="p"]').getByRole('button', { name: /style/i }).click();
    const points = page.getByRole('radiogroup', { name: 'Point style' });
    await points.getByRole('radio', { name: 'point points', exact: true }).press('ArrowRight');
    assert.equal(await points.getByRole('radio', { name: 'open points', exact: true }).getAttribute('aria-checked'), 'true');
  });
  await check('3D curve styles expose working opacity but not unsupported dash patterns', async () => {
    // A space curve: in 3D, `y=x` is a plane (a surface), not a curve.
    await fixture([{ id: 'curve', latex: '\\left(\\cos t,\\sin t,t\\right)' }], { mode: '3d' });
    await page.locator('[data-row="curve"]').getByRole('button', { name: /style/i }).click();
    assert.equal(await page.getByRole('button', { name: 'dashed', exact: true }).count(), 0);
    assert.equal(await page.getByRole('slider', { name: 'Opacity', exact: true }).count(), 1);
  });
  await check('3D surface style offers opacity, which changes the picture, and no thickness', async () => {
    await fixture([{ id: 'surface', latex: 'z=x*x+y*y' }], { mode: '3d' });
    await page.locator('[data-row="surface"]').getByRole('button', { name: /style/i }).click();
    assert.equal(await page.getByRole('slider', { name: 'Thickness', exact: true }).count(), 0);
    const plot = () => page.locator('[data-plot]').screenshot({ animations: 'disabled' });
    const solid = await plot();
    const opacity = page.getByRole('slider', { name: 'Opacity', exact: true });
    await opacity.focus(); await page.keyboard.press('Home');
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].opacity < 0.2);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    assert.ok(!solid.equals(await plot()), 'the surface is see-through');
  });
  for (const mode of ['2d', '3d']) await check(`${mode} redraws the current graph after WebGL context restoration`, async () => {
    await fixture([{ id: 'g', latex: mode === '2d' ? 'y=x*x' : 'z=x*x+y*y' }], { mode });
    const canvas = page.locator('[data-plot] canvas').nth(mode === '2d' ? 1 : 0);
    const screenshot = () => page.locator('[data-plot]').screenshot({ animations: 'disabled' });
    await page.mouse.move(0, 0);
    const before = await screenshot();
    await canvas.evaluate(element => {
      const gl = element.getContext('webgl2');
      const loss = gl.getExtension('WEBGL_lose_context');
      if (!loss) throw new Error('WEBGL_lose_context unavailable');
      window.__restoreWebGL = () => new Promise(resolve => {
        element.addEventListener('webglcontextrestored', resolve, { once: true });
        loss.restoreContext();
      });
      return new Promise(resolve => {
        element.addEventListener('webglcontextlost', resolve, { once: true });
        loss.loseContext();
      });
    });
    const blank = await screenshot();
    assert.notDeepEqual(blank, before, 'context loss made the WebGL drawing disappear');
    await page.evaluate(() => Promise.race([
      window.__restoreWebGL(), new Promise((_, reject) => setTimeout(() => reject(new Error('WebGL did not restore')), 4000)),
    ]));
    assert.deepEqual(await screenshot(), before, 'the restored renderer repainted the same scene');
  });
  await check('undefined-variable suggestions create a working slider', async () => {
    await fixture([{ id: 'g', latex: 'y=b*x' }]);
    await page.locator('[data-row="g"]').getByRole('button', { name: 'Add slider b', exact: true }).click();
    await page.waitForFunction(() => window.__audit.useGraph.getState().rows.some(r => r.latex === 'b=1') && !window.__audit.useScene.getState().result.rows.get('g').missing.length);
    assert.equal(await page.getByRole('button', { name: /^Play/ }).count(), 1);
  });
  await check('dragging a slider-driven point updates the parameter, leaves the camera still and supports Undo', async () => {
    await fixture([a({ latex: 'a=0', slider: { min: -1, max: 1, step: 0 } }), { id: 'point', latex: String.raw`\left(a,1\right)` }]);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const before = (await state()).view, box = await page.locator('[data-plot]').boundingBox();
    const x = value => box.x + (value - before.xMin) / (before.xMax - before.xMin) * box.width;
    const y = box.y + (before.yMax - 1) / (before.yMax - before.yMin) * box.height;
    await page.mouse.move(x(0), y); await page.mouse.down();
    await page.mouse.move(x(0.5), y, { steps: 5 }); await page.mouse.up();
    assert.ok(Math.abs(Number((await state()).rows[0].latex.split('=')[1]) - 0.5) < 0.01);
    assert.deepEqual((await state()).view, before);
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    assert.equal((await state()).rows[0].latex, 'a=0');
  });
  await check('point dragging projects onto a shared slider and honors its bounds and step', async () => {
    const settings = await page.evaluate(() => ({ ...window.__audit.model.DEFAULT_SETTINGS, lockAspect: false }));
    const view = { xMin: -4, xMax: 4, yMin: -1, yMax: 5 };
    await fixture([
      a({ latex: 'a=0', slider: { min: 0, max: 2, step: 1 } }),
      { id: 'point', latex: String.raw`\left(a,a\right)` },
    ], { view, settings });
    const box = await page.locator('[data-plot]').boundingBox();
    const x = value => box.x + (value - view.xMin) / (view.xMax - view.xMin) * box.width;
    const y = value => box.y + (view.yMax - value) / (view.yMax - view.yMin) * box.height;
    const sx = box.width / (view.xMax - view.xMin);
    const sy = box.height / (view.yMax - view.yMin);
    // Start from (0,0) and choose a horizontal motion whose pixel projection is
    // just under a=1, then drag both coordinates past the configured maximum.
    const horizontal = 0.9 * (1 + (sy / sx) ** 2);
    assert.ok(horizontal < view.xMax);
    await page.mouse.move(x(0), y(0));
    await page.mouse.down();
    await page.mouse.move(x(horizontal), y(0), { steps: 5 });
    assert.equal((await state()).rows[0].latex, 'a=1');
    await page.mouse.move(x(3.5), y(4), { steps: 5 });
    await page.mouse.up();
    assert.equal((await state()).rows[0].latex, 'a=2');
  });
  await check('hiding a point disables its click action', async () => {
    const view = { xMin: -4, xMax: 4, yMin: -4, yMax: 4 };
    const box = await page.locator('[data-plot]').boundingBox();
    const x = box.x + box.width / 2, y = box.y + box.height / 2;
    for (const hidePoints of [false, true]) {
      await fixture([a({ latex: 'a=0' }), { id: 'point', latex: '(0,0)', click: 'a->a+1', hidePoints }], { view });
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      await page.mouse.click(x, y);
      if (!hidePoints) await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].latex === 'a=1');
      else {
        await page.waitForFunction(() => !window.__audit.useScene.getState().busy);
        assert.equal((await state()).rows[0].latex, 'a=0');
        assert.equal((await state()).past, 0);
      }
    }
  });
  await check('SVG embeds readable remote images and reports omitted images', async () => {
    const ok = 'https://images.test/readable.svg', denied = 'https://images.test/unavailable.svg';
    const body = '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1"/></svg>';
    await page.route(ok, route => route.fulfill({ body, headers: { 'Access-Control-Allow-Origin': '*', 'Content-Type': 'image/svg+xml' } }));
    await page.route(denied, route => route.fulfill({ status: 404 }));
    try {
      const pictures = await page.evaluate(([ok, denied]) => [
        window.__audit.model.newImage(ok, 'Readable', 1), window.__audit.model.newImage(denied, 'Unavailable', 1),
      ], [ok, denied]);
      await fixture(pictures);
      await page.locator('[data-plot] img').first().waitFor();
      await page.getByRole('button', { name: 'Export', exact: true }).click();
      const pending = page.waitForEvent('download');
      await page.getByRole('menuitem', { name: 'Export SVG', exact: true }).click();
      const svg = (await readFile(await (await pending).path())).toString();
      assert.ok(svg.includes(`data:image/svg+xml;base64,${Buffer.from(body).toString('base64')}`));
      assert.ok(!svg.includes('images.test'));
      await page.getByRole('alert').filter({ hasText: '1 image could not be included in the SVG export.' }).waitFor();
    } finally {
      await page.unroute(ok);
      await page.unroute(denied);
    }
  });
  await check('autosave restores rows, settings and paused playback after a real reload', async () => {
    await fixture([a({ playing: true })], { title: 'Persisted graph', settings: { ...(await state()).settings, grid: false } });
    await page.getByRole('button', { name: /^Pause/ }).click();
    await page.waitForFunction(() => {
      const saved = JSON.parse(sessionStorage.getItem('locus:autosave:v1') || 'null');
      return saved?.title === 'Persisted graph' && saved.rows[0]?.playing === false;
    });
    const before = await state();
    await page.reload(); await page.waitForSelector('[data-math-editor]'); await connect();
    assert.equal(await page.getByRole('textbox', { name: 'Graph title', exact: true }).inputValue(), 'Persisted graph');
    assert.deepEqual((await state()).rows, before.rows);
    assert.equal((await state()).settings.grid, false);
    assert.equal((await state()).past, 0);
  });

  // The math field and the app around it: undo steps, focus, suggestions, grids and the keypad.
  const field = (id = 'e') => page.locator(`[data-row="${id}"] .math-field`).first();
  const row = async (id = 'e') => (await state()).rows.find(r => r.id === id);
  const empty = async (latex = '', ...more) => { await fixture([{ id: 'e', latex }, ...more]); await field().click(); };
  const type = text => page.keyboard.type(text, { delay: 10 });
  const press = async (...keys) => { for (const key of keys) await page.keyboard.press(key); };
  const undo = async () => { await press('Control+z'); };
  const pasteText = text => page.evaluate(text => {
    const data = new DataTransfer(); data.setData('text/plain', text);
    document.activeElement.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
  }, text);

  await check('deleting a selection right after typing it undoes on its own', async () => {
    await empty(); await type('x+1'); await press('ControlOrMeta+a', 'Backspace');
    assert.equal((await row()).latex, '');
    await undo(); assert.equal((await row()).latex, 'x+1');
    // The selection came back with it, so typing replaces it again.
    await type('y'); assert.equal((await row()).latex, 'y');
    await undo(); assert.equal((await row()).latex, 'x+1');
  });
  await check('a paste is its own undo step, before and after', async () => {
    await empty(); await type('a+'); await pasteText('b+c'); await type('+d');
    assert.equal((await row()).latex, 'a+b+c+d');
    await undo(); assert.equal((await row()).latex, 'a+b+c');
    await undo(); assert.equal((await row()).latex, 'a+');
  });
  await check('undo and redo put the caret back where the edit was', async () => {
    await empty('1+2+3'); await press('Home', 'ArrowRight'); await type('x');
    assert.equal((await row()).latex, '1x+2+3');
    await undo(); await type('7'); assert.equal((await row()).latex, '17+2+3');
    await undo(); await type('x'); await undo(); await press('Control+Shift+z');
    await type('y'); assert.equal((await row()).latex, '1xy+2+3');
  });
  await check('undo while an underscored name is buffered drops the buffer', async () => {
    await empty(); await type('1+'); await page.waitForTimeout(700);
    await type('speed_a'); await undo(); await type('t');
    assert.ok(!(await row()).latex.includes('_'), (await row()).latex);
  });
  await check('a suggestion taken after the underscore replaces the letters and undoes in one step', async () => {
    await empty('1+'); await type('speed_'); await page.locator('[data-completing]').waitFor(); await press('Tab');
    const { latex } = await row();
    assert.equal(latex.match(/speed/g).length, 1, latex);
    assert.match(latex, /at/);
    await undo(); assert.ok(!(await row()).latex.includes('left('), (await row()).latex);
  });
  await check('Shift+Tab leaves the suggestion alone, and Tab takes it inside a table cell', async () => {
    await empty(); await type('nor'); await page.locator('[data-completing]').waitFor(); await press('Shift+Tab');
    assert.equal((await row()).latex, 'nor');
    await empty(); await type('table'); await page.waitForFunction(() => window.__audit.useGraph.getState().rows[0].kind === 'table');
    await type('nor'); await page.locator('[data-completing]').waitFor(); await press('Tab');
    assert.match((await state()).rows[0].columns[0].values[0], /normaldist/);
  });
  await check('typing goes on after Backspace in the only row, after `table`, and after undoing a new row', async () => {
    await empty(); await press('Backspace'); await type('x');
    assert.deepEqual((await state()).rows.map(r => r.latex), ['x']);
    await empty(); await type('table5');
    assert.equal((await state()).rows[0].columns[0].values[0], '5');
    await undo(); await undo(); assert.equal((await state()).rows[0].kind, 'expression');
    await type('y'); assert.match((await state()).rows[0].latex, /y/);
    await empty('x'); await press('Enter'); await undo(); await type('y');
    assert.deepEqual((await state()).rows.map(r => r.latex), ['xy']);
  });
  await check('`matrix` opens a grid only where the row can be split', async () => {
    for (const text of ['1/matrix', 'x^matrix', '1/#24']) {
      await empty(); await type(text);
      const { matrix, latex } = await row();
      assert.equal(matrix, undefined, latex);
    }
    await empty(); await type('matrx'); await press('Backspace'); await type('ix');
    assert.ok((await row()).matrix);
  });
  await check('taking an empty grid away pairs the brackets and keeps the caret at the join', async () => {
    await empty(); await type('tan(matrix'); await page.locator('[data-cell="0:0"] [data-math-editor]').waitFor();
    await press('Backspace'); await type('x');
    assert.equal((await row()).latex, String.raw`\tan\left(x\right)`);
    await empty('1++2'); await press('Home', 'ArrowRight', 'ArrowRight'); await type('matrix');
    await page.locator('[data-cell="0:0"] [data-math-editor]').waitFor();
    await press('Backspace'); await type('x');
    assert.equal((await row()).latex, '1+x+2');
  });
  await check('several pasted lines make rows and pasted cells a table, each undone in one step', async () => {
    const list = () => page.evaluate(() => window.__audit.useGraph.getState().rows.map(r => r.kind === 'table' ? r.columns.map(c => c.values) : r.latex));
    await empty('y='); await pasteText('x\r\n\r\ny=x^2/3\ny=2x\n');
    assert.deepEqual(await list(), ['y=x', 'y=\\frac{x^{2}}{3}', 'y=2x']);
    await press('ControlOrMeta+z'); assert.deepEqual(await list(), ['y=']);
    await empty(); await pasteText('1\t2\n3\t4');
    assert.deepEqual(await list(), [[['1', '3'], ['2', '4']]]);
    await press('ControlOrMeta+z'); assert.deepEqual(await list(), ['']);
  });
  await check('Hide keypad is clear of the keys at every width', async () => {
    await page.evaluate(() => window.__audit.useGraph.setState({ keypad: true }));
    for (const width of [680, 800, 1024, 1100, 1160, 1280]) {
      await page.setViewportSize({ width, height: 800 });
      const gap = await page.evaluate(() => Math.min(...[...document.querySelectorAll('.keypad-keys button')].map(b => b.getBoundingClientRect().left))
        - document.querySelector('[aria-label="Hide keypad"]').getBoundingClientRect().right);
      assert.ok(gap > 0, `${width}px: ${gap}`);
    }
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.evaluate(() => window.__audit.useGraph.setState({ keypad: false }));
  });
  await check('the editor points a screen reader at the chosen suggestion', async () => {
    await empty(); await type('hist'); await page.waitForSelector('[data-hint=complete]');
    const chosen = () => page.evaluate(() => document.getElementById(document.activeElement.getAttribute('aria-activedescendant'))?.dataset.suggestion);
    assert.equal(await chosen(), 'histogram');
    await press('Escape'); assert.equal(await page.evaluate(() => document.activeElement.hasAttribute('aria-activedescendant')), false);
  });
  await check('keypad functions stay whole after a letter, and its square needs an operand', async () => {
    await empty('c'); await page.evaluate(() => window.__audit.useGraph.setState({ keypad: true }));
    const keypad = page.getByRole('region', { name: 'Math keypad' });
    await keypad.getByRole('button', { name: 'functions', exact: true }).click();
    await keypad.getByRole('button', { name: 'dot', exact: true }).click();
    assert.equal((await row()).latex, String.raw`c\operatorname{dot}\left(\right)`);
    await undo(); assert.equal((await row()).latex, 'c');
    await press('ControlOrMeta+a', 'Backspace'); await keypad.getByTitle('Square', { exact: true }).click();
    assert.equal((await row()).latex, '');
    await type('x'); await keypad.getByTitle('Square', { exact: true }).click(); await type('+1');
    assert.equal((await row()).latex, 'x^{2}+1');
  });

  assert.deepEqual(errors, [], 'unhandled browser exceptions');
  assert.deepEqual(failures, [], 'interaction failures (screenshots in /tmp/locus-interaction-failures)');
  console.log(`All ${checks} application interaction checks passed.`);
} finally { await browser.close(); server?.kill(); }
