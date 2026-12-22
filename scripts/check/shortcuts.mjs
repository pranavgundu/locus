// The app-wide keyboard shortcuts (src/lib/shortcuts.ts) and the editor's word keys, pressed for real in the
// app.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5198';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5198', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const platforms = process.env.LOCUS_PLATFORM ? [process.env.LOCUS_PLATFORM] : ['MacIntel', 'Win32'];
let page;
const errors = [], failures = [];
let checks = 0;

const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push({ name, error: String(error) }); console.error(`FAIL ${name}: ${error}`); }
};
const fixture = (rows, extra = {}) => page.evaluate(({ rows, extra }) => {
  const { useGraph, model } = window.__audit;
  useGraph.setState({ title: 'Shortcuts', mode: '2d', settings: { ...model.DEFAULT_SETTINGS, lockAspect: false },
    view: { xMin: -10, xMax: 10, yMin: -10, yMax: 10 }, camera: model.DEFAULT_CAMERA,
    rows: rows.map(r => r.kind ? r : model.expression(r.latex ?? '', 'oxblood', r)),
    selection: [], focus: null, active: null, past: [], future: [], lastEdit: null, keypad: false, ...extra });
}, { rows, extra });
const graph = () => page.evaluate(() => {
  const { rows, settings, view, mode, selection, keypad } = window.__audit.useGraph.getState();
  return { rows, settings, view, mode, selection, keypad };
});
const ids = async () => (await graph()).rows.map(r => r.id);
/** Click into a row's editor, caret at the end. */
const edit = async id => {
  await page.locator(`[data-row="${id}"] [data-math-editor]`).first().click();
  await page.keyboard.press('End');
};
const focusedRow = () => page.evaluate(() => document.activeElement?.closest('[data-row]')?.getAttribute('data-row') ?? null);

try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  for (const platform of platforms) {
  page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(String(error)));
  await page.addInitScript(platform => Object.defineProperty(Navigator.prototype, 'platform', { get: () => platform }), platform);
  await page.goto(url, { timeout: 60_000 });
  await page.waitForSelector('[data-math-editor]');
  await page.evaluate(async () => {
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
    const [{ useGraph }, model] = await Promise.all([import(loaded('/src/state/store.ts')), import(loaded('/src/state/model.ts'))]);
    window.__audit = { useGraph, model };
  });
  const mac = await page.evaluate(() => /Mac|iPhone|iPad/.test(navigator.platform));
  console.log(`\nChecking the ${mac ? 'Mac' : 'Windows and Linux'} bindings`);
  // The table's keys, as Playwright names them.
  const K = mac
    ? { mod: 'Meta', app: 'Control+Meta', keypad: 'Control+k', angle: 'Control+d', hide: 'Meta+Shift+h', zoom: 'Control', word: 'Alt' }
    : { mod: 'Control', app: 'Control+Alt', keypad: 'Alt+k', angle: 'Alt+d', hide: 'Alt+Shift+h', zoom: 'Alt', word: 'Control' };

  await check('the shortcuts dialog opens from the keyboard and lists the keys', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }]);
    await edit('a');
    await page.keyboard.press(`${K.mod}+Slash`);
    const dialog = page.getByRole('dialog', { name: 'Keyboard shortcuts' });
    await dialog.waitFor();
    assert.ok(await dialog.getByText('Duplicate the current row').isVisible());
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
  });

  await check('new rows land after the current row and take the keyboard', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }, { id: 'b', latex: 'b=2' }]);
    await edit('a');
    await page.keyboard.press(`${K.app}+x`);
    let rows = await ids();
    assert.equal(rows.length, 3);
    assert.equal(rows[0], 'a'); assert.equal(rows[2], 'b');
    await page.waitForFunction(id => document.activeElement?.closest('[data-row]')?.getAttribute('data-row') === id, rows[1]);
    await page.keyboard.press(`${K.app}+o`);
    rows = (await graph()).rows;
    assert.equal(rows[2].kind, 'note');
    await page.keyboard.press(`${K.app}+t`);
    assert.equal((await graph()).rows[3].kind, 'table');
  });

  await check('a new folder from inside a folder nests in it, after the current row', async () => {
    await fixture([
      { id: 'f', kind: 'folder', title: 'F', collapsed: false, hidden: false },
      { id: 'a', latex: 'a=1', folder: 'f' }, { id: 'b', latex: 'b=2', folder: 'f' }, { id: 'c', latex: 'c=3' },
    ]);
    await edit('a');
    await page.keyboard.press(`${K.app}+f`);
    const rows = (await graph()).rows;
    assert.deepEqual(rows.map(r => r.id).filter(id => ['f', 'a', 'b', 'c'].includes(id)), ['f', 'a', 'b', 'c']);
    assert.equal(rows[2].kind, 'folder');
    assert.equal(rows[2].folder, 'f');
    assert.equal(rows[3].id, 'b');
  });

  await check('duplicate, hide and delete act on the row being edited, each one undo step', async () => {
    await fixture([{ id: 'a', latex: 'y=x' }, { id: 'b', latex: 'y=2x' }]);
    await edit('a');
    await page.keyboard.press('Control+Shift+c');
    let rows = (await graph()).rows;
    assert.equal(rows.length, 3);
    assert.equal(rows[1].latex, 'y=x');
    assert.notEqual(rows[1].id, 'a');
    assert.equal(await focusedRow(), rows[1].id);
    await page.keyboard.press(K.hide);
    assert.equal((await graph()).rows[1].hidden, true);
    await page.keyboard.press(K.hide);
    assert.equal((await graph()).rows[1].hidden, false);
    await page.keyboard.press('Control+Shift+d');
    rows = (await graph()).rows;
    assert.deepEqual(rows.map(r => r.id), ['a', 'b']);
    await page.waitForFunction(() => document.activeElement?.closest('[data-row]')?.getAttribute('data-row') === 'b');
    await page.keyboard.press(`${K.mod}+z`);
    assert.equal((await graph()).rows.length, 3);
  });

  await check('Alt+arrows move the row being edited and keep the caret in it', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }, { id: 'b', latex: 'b=2' }, { id: 'c', latex: 'c=3' }]);
    await edit('a');
    await page.keyboard.press('Alt+ArrowDown');
    await page.keyboard.press('Alt+ArrowDown');
    assert.deepEqual(await ids(), ['b', 'c', 'a']);
    await page.waitForFunction(() => document.activeElement?.closest('[data-row]')?.getAttribute('data-row') === 'a');
    await page.keyboard.type('0');
    assert.equal((await graph()).rows[2].latex, 'a=10');
    await page.keyboard.press('Alt+ArrowUp');
    assert.deepEqual(await ids(), ['b', 'a', 'c']);
  });

  await check('Backspace deletes only rows chosen in the list', async () => {
    const abc = [{ id: 'a', latex: 'a=1' }, { id: 'b', latex: 'b=2' }, { id: 'c', latex: 'y=x' }];
    const kept = async why => assert.deepEqual(await ids(), ['a', 'b', 'c'], why);
    await fixture(abc, { chosen: false });
    await edit('c');
    await page.keyboard.press(`${K.mod}+Slash`);
    await page.getByRole('dialog', { name: 'Keyboard shortcuts' }).waitFor();
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => !document.querySelector('[role=dialog]'));
    await page.keyboard.press('Backspace'); await kept('after the help');
    await page.evaluate(() => document.activeElement.blur());
    await page.keyboard.press('Backspace'); await kept('with the page focused');
    await edit('b'); await page.keyboard.press('Shift+Tab');
    await page.keyboard.press('Backspace'); await kept('at the number of a row being edited');
    await page.locator('[data-row="b"] .expression-gutter').click(); await page.keyboard.press('Escape');
    await page.waitForFunction(() => document.activeElement?.matches('.expression-gutter'));
    await page.keyboard.press(`${K.app}+p`);
    await page.waitForSelector('[data-present]');
    await page.keyboard.press('Backspace'); await kept('while presenting');
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => document.activeElement?.matches('.expression-gutter'));
    await page.keyboard.press('Backspace');
    assert.deepEqual(await ids(), ['a', 'c']);
    assert.equal(await focusedRow(), 'c');
    await page.keyboard.press('Backspace');
    assert.deepEqual(await ids(), ['a', 'c'], 'a second press deletes nothing more');
  });

  await check('duplicate, move and delete act on every selected row', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }, { id: 'b', latex: 'b=2' }, { id: 'c', latex: 'c=3' }, { id: 'd', latex: 'd=4' }]);
    for (const id of ['a', 'b']) await page.locator(`[data-row="${id}"] .expression-gutter`).click({ modifiers: ['Shift'] });
    await page.keyboard.press('Alt+ArrowDown');
    assert.deepEqual(await ids(), ['c', 'a', 'b', 'd']);
    await page.keyboard.press('Control+Shift+c');
    assert.deepEqual((await graph()).rows.map(r => r.latex), ['c=3', 'a=1', 'b=2', 'a=1', 'b=2', 'd=4']);
    await page.keyboard.press('Control+Shift+d');
    assert.deepEqual(await ids(), ['c', 'a', 'b', 'd']);
  });

  await check('a row moves into the folder beside it and out again, caret and all', async () => {
    await fixture([{ id: 'f', kind: 'folder', title: 'F', collapsed: true, hidden: false }, { id: 'x', latex: 'x_1=1', folder: 'f' }, { id: 'a', latex: 'a=1' }, { id: 'b', latex: 'b=2' }]);
    await edit('a');
    const [into, out] = mac ? ['Control+Meta+BracketRight', 'Control+Meta+BracketLeft'] : ['Alt+BracketRight', 'Alt+BracketLeft'];
    await page.keyboard.press(into);
    let { rows } = await graph();
    assert.deepEqual(rows.map(r => [r.id, r.folder ?? null]), [['f', null], ['x', 'f'], ['a', 'f'], ['b', null]]);
    assert.equal(rows[0].collapsed, false);
    await page.keyboard.press(out);
    await page.keyboard.type('0');
    rows = (await graph()).rows;
    assert.deepEqual(rows.map(r => [r.id, r.folder ?? null]), [['f', null], ['x', 'f'], ['a', null], ['b', null]]);
    assert.equal(rows[2].latex, 'a=10');
  });

  await check('the arrows walk through notes and folders, and stay in sight', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }, { id: 'n', kind: 'note', text: 'note' }, { id: 'f', kind: 'folder', title: 'F', collapsed: false, hidden: false }, { id: 'e', latex: '', folder: 'f' }, { id: 'm', kind: 'note', text: '' }]);
    await edit('a');
    for (const id of ['n', 'f', 'e', 'm']) { await page.keyboard.press('ArrowDown'); assert.equal(await focusedRow(), id); }
    await page.keyboard.press('Backspace');
    assert.deepEqual(await ids(), ['a', 'n', 'f', 'e']);
    assert.equal(await focusedRow(), 'e');
    for (const id of ['f', 'n', 'a']) { await page.keyboard.press('ArrowUp'); assert.equal(await focusedRow(), id); }
    await fixture(Array.from({ length: 40 }, (_, i) => ({ id: `r${i}`, latex: `y=x+${i}` })));
    await edit('r8');
    const visible = id => page.waitForFunction(id => {
      const row = document.querySelector(`[data-row="${id}"]`).getBoundingClientRect(), list = document.querySelector('.expression-scroll').getBoundingClientRect();
      return row.top >= list.top - 1 && row.bottom <= list.bottom + 1;
    }, id);
    for (let i = 0; i < 12; i++) await page.keyboard.press('ArrowDown');
    await visible('r20');
    for (let i = 0; i < 6; i++) await page.keyboard.press('Alt+ArrowDown');
    await visible('r20');
  });

  await check('the help opens where / is a shifted key', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }]);
    await page.evaluate(mac => window.dispatchEvent(new KeyboardEvent('keydown', { key: '/', code: 'Digit7', shiftKey: true, metaKey: mac, ctrlKey: !mac, bubbles: true, cancelable: true })), mac);
    await page.getByRole('dialog', { name: 'Keyboard shortcuts' }).waitFor();
    await page.keyboard.press('Escape');
  });

  await check('folders collapse and expand all at once', async () => {
    await fixture([
      { id: 'f', kind: 'folder', title: 'F', collapsed: false, hidden: false }, { id: 'a', latex: 'a=1', folder: 'f' },
      { id: 'g', kind: 'folder', title: 'G', collapsed: false, hidden: false }, { id: 'b', latex: 'b=1', folder: 'g' },
    ]);
    await edit('a');
    await page.keyboard.press('Alt+Shift+ArrowUp');
    assert.ok((await graph()).rows.filter(r => r.kind === 'folder').every(r => r.collapsed));
    await page.keyboard.press('Alt+Shift+ArrowDown');
    assert.ok((await graph()).rows.filter(r => r.kind === 'folder').every(r => !r.collapsed));
  });

  await check('keypad, degrees and 2D/3D switch from anywhere, even mid-expression', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }]);
    await edit('a');
    await page.keyboard.press(K.keypad);
    assert.equal((await graph()).keypad, true);
    await page.keyboard.press(K.keypad);
    await page.keyboard.press(K.angle);
    assert.equal((await graph()).settings.angleMode, 'degrees');
    await page.keyboard.press(`${K.app}+3`);
    assert.equal((await graph()).mode, '3d');
    await page.keyboard.press(`${K.app}+3`);
    assert.equal((await graph()).mode, '2d');
    // None of it typed into the expression.
    assert.equal((await graph()).rows[0].latex, 'a=1');
  });

  await check('zoom keys work from the list; a focused graph pans with the arrows', async () => {
    await fixture([{ id: 'a', latex: 'y=x' }]);
    await edit('a');
    await page.keyboard.press(`${K.zoom}+Equal`);
    let { view } = await graph();
    assert.ok(view.xMax - view.xMin < 20, `zoomed in: ${JSON.stringify(view)}`);
    await page.keyboard.press(`${K.zoom}+Digit0`);
    await page.keyboard.press(`${K.app}+j`);
    const before = (await graph()).view;
    await page.keyboard.press('ArrowRight');
    view = (await graph()).view;
    assert.ok(view.xMin > before.xMin && Math.abs((view.xMax - view.xMin) - (before.xMax - before.xMin)) < 1e-9, 'panned right');
    await page.keyboard.press('Minus');
    view = (await graph()).view;
    assert.ok(view.xMax - view.xMin > before.xMax - before.xMin, 'zoomed out');
  });

  await check('select all and delete work from the list when nothing is being typed', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }, { id: 'b', latex: 'b=2' }]);
    await page.locator('[data-plot]').click({ position: { x: 600, y: 300 } });
    await page.keyboard.press(`${K.mod}+a`);
    assert.deepEqual((await graph()).selection, ['a', 'b']);
    await page.keyboard.press('Escape');
    assert.deepEqual((await graph()).selection, []);
  });

  await check('words: move over a name, delete one, select one', async () => {
    await fixture([{ id: 'a', latex: '' }]);
    await edit('a');
    await page.keyboard.type('abc+12');
    await page.keyboard.press(`${K.word}+Backspace`);
    assert.equal((await graph()).rows[0].latex, 'abc+');
    await page.keyboard.press(`${K.word}+ArrowLeft`);
    await page.keyboard.press(`${K.word}+ArrowLeft`);
    await page.keyboard.type('q');
    assert.equal((await graph()).rows[0].latex, 'qabc+');
    await page.keyboard.press(`${K.word}+Shift+ArrowRight`);
    await page.keyboard.press('Backspace');
    assert.equal((await graph()).rows[0].latex, 'q+');
  });

  await check('clicking the graph gives it the keyboard: arrows pan instead of typing', async () => {
    await fixture([{ id: 'a', latex: 'y=x' }]);
    await edit('a');
    await page.locator('[data-plot]').click({ position: { x: 500, y: 300 } });
    const before = (await graph()).view;
    await page.keyboard.press('ArrowRight');
    assert.ok((await graph()).view.xMin > before.xMin, 'panned');
    await page.keyboard.press('Minus');
    assert.equal((await graph()).rows[0].latex, 'y=x');
  });

  await check('Alt+arrows on a focused 3D graph turn it rather than moving a row', async () => {
    await fixture([{ id: 'a', latex: 'a=1' }, { id: 'b', latex: 'b=2' }], { mode: '3d', selection: ['a'] });
    await page.getByRole('application', { name: /3D graph/ }).focus();
    await page.keyboard.press('Alt+ArrowDown');
    assert.deepEqual(await ids(), ['a', 'b']);
  });

  if (!mac) await check('AltGr characters (reported as Ctrl+Alt) still type: Czech [ and French #', async () => {
    await fixture([{ id: 'a', latex: '' }]);
    await edit('a');
    for (const [key, code] of [['[', 'KeyF'], [']', 'KeyG'], ['#', 'KeyX'], ['#', 'Digit3'], ['ł', 'KeyL']]) {
      const handled = await page.evaluate(({ key, code }) => {
        const event = new KeyboardEvent('keydown', { key, code, ctrlKey: true, altKey: true, bubbles: true, cancelable: true });
        document.activeElement.dispatchEvent(event);
        return event.defaultPrevented;
      }, { key, code });
      assert.equal(handled, false, `${key} on ${code} was taken as a shortcut`);
    }
    const { rows, mode, settings } = await graph();
    assert.equal(rows.length, 1);
    assert.equal(mode, '2d');
    assert.equal(settings.angleMode, 'radians');
  });

  await page.close();
  }

  assert.deepEqual(errors, [], 'unhandled browser exceptions');
  assert.deepEqual(failures, [], 'shortcut failures');
  console.log(`All ${checks} shortcut checks passed.`);
} finally { await browser.close(); server?.kill(); }
