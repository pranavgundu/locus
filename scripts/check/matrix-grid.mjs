// Run against `bun run dev`: LOCUS_URL=http://127.0.0.1:1420 node scripts/check/matrix-grid.mjs
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
const browser = await chromium.launch({ headless: true });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
const errors = [];
page.on('pageerror', error => errors.push(String(error)));
const fill = async (selector, text) => {
  await page.locator(selector).click();
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+a' : 'Control+a');
  await page.keyboard.type(text);
};
try {
  await page.goto(process.env.LOCUS_URL || 'http://127.0.0.1:1420');
  await page.waitForSelector('[data-math-editor]');
  const field = page.locator('[data-math-editor] textarea').first();
  await field.focus();
  await page.keyboard.type('A=Matrix');
  // The word, capitalised or not, becomes a 2×2 grid and focus lands in its first cell.
  await page.getByLabel('Row 2, column 2').waitFor();
  assert.equal(await page.locator('[data-cell]').count(), 4);
  const corner = page.getByRole('button', { name: /^Resize matrix/ });
  assert.match(await corner.getAttribute('aria-label'), /2 by 2/);
  await page.waitForFunction(() => document.activeElement?.closest('[data-cell]')?.getAttribute('data-cell') === '0:0');
  // Tab walks the cells in reading order.
  for (const [i, text] of ['1', '2', '3', '4'].entries()) {
    assert.equal(await page.evaluate(() => document.activeElement?.closest('[data-cell]')?.getAttribute('data-cell')), ['0:0', '0:1', '1:0', '1:1'][i]);
    await page.keyboard.type(text);
    if (i < 3) await page.keyboard.press('Tab');
  }
  // Drag the corner one cell right and two down: 4×3, typed cells kept.
  const pitch = async () => {
    const [a, b, c] = await Promise.all(['0:0', '0:1', '1:0'].map(k => page.locator(`[data-cell="${k}"]`).boundingBox()));
    return { x: b.x - a.x, y: c.y - a.y };
  };
  const step = await pitch();
  const drag = async (cols, rows, release = true) => {
    const box = await corner.boundingBox();
    const x = box.x + box.width / 2, y = box.y + box.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + cols * step.x, y + rows * step.y, { steps: 8 });
    if (release) await page.mouse.up();
  };
  await drag(1, 2, false);
  // Mid-drag the grid previews the size; nothing is written until release.
  await page.waitForFunction(() => document.querySelectorAll('[data-cell]').length === 12);
  await page.mouse.up();
  assert.match(await corner.getAttribute('aria-label'), /4 by 3/);
  assert.equal(await page.getByLabel('Row 2, column 1').getAttribute('data-value'), '3');
  assert.equal(await page.getByLabel('Row 2, column 2').getAttribute('data-value'), '4');
  // Shrinking back keeps the cells that still fit, and the drag is one undo step.
  await drag(-1, -2);
  await page.waitForFunction(() => document.querySelectorAll('[data-cell]').length === 4);
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+z' : 'Control+z');
  await page.waitForFunction(() => document.querySelectorAll('[data-cell]').length === 12);
  // Arrow keys on the corner resize one step at a time: 4×3 → 4×2.
  await corner.focus();
  await page.keyboard.press('ArrowLeft');
  await page.waitForFunction(() => document.querySelectorAll('[data-cell]').length === 8);
  // Back to 2×2 for the operations below.
  await drag(-9, -9);
  await page.waitForFunction(() => document.querySelectorAll('[data-cell]').length === 1);
  await drag(1, 1);
  await page.waitForFunction(() => document.querySelectorAll('[data-cell]').length === 4);
  assert.equal(await page.getByLabel('Row 1, column 1').getAttribute('data-value'), '1');
  for (const [k, text] of [['0:1', '2'], ['1:0', '3'], ['1:1', '4']]) await fill(`[data-cell="${k}"]`, text);
  // Cells are math: `1/2` typed in a cell is a fraction, and each cell is shaded apart from its neighbours.
  await fill('[data-cell="0:1"]', '1/2');
  await page.waitForFunction(() => document.querySelector('[data-cell="0:1"]')?.dataset.value === '\\frac{1}{2}');
  await page.locator('[data-cell="1:1"]').click();
  assert.ok(await page.locator('[data-cell="0:1"] .mf-frac').count(), 'the fraction renders while the cell is closed');
  const shade = await page.locator('[data-cell="1:0"]').evaluate(el => getComputedStyle(el).backgroundColor);
  assert.notEqual(shade, 'rgba(0, 0, 0, 0)', 'matrix cells are shaded');
  await fill('[data-cell="0:1"]', '2');
  // Operations on the named matrix.
  await page.getByLabel('Row 2, column 2').focus();
  await page.keyboard.press('Enter');
  for (const text of ['det(A)', 'rref(A)', 'adj(A)']) {
    await page.keyboard.type(text);
    await page.keyboard.press('Enter');
  }
  await page.waitForFunction(() => document.body.innerText.includes('= −2') || document.body.innerText.includes('= -2'));
  // The word typed inside brackets puts the grid there: `det(matrix` reads det of the grid.
  await page.keyboard.type('det(matrix');
  await page.waitForFunction(() => document.querySelectorAll('[data-matrix]').length === 2);
  await page.waitForFunction(() => document.activeElement?.closest('[data-cell]')?.getAttribute('data-cell') === '0:0');
  for (const [i, text] of ['2', '0', '0', '3'].entries()) { await page.keyboard.type(text); if (i < 3) await page.keyboard.press('Tab'); }
  await page.waitForFunction(() => document.body.innerText.includes('= 6'));
  // Right from the last cell enters the field after the grid, before its `)`.
  await page.keyboard.press('ArrowRight');
  await page.keyboard.type('*2');
  await page.waitForFunction(() => document.body.innerText.includes('= 24'));

  await page.waitForFunction(() => document.querySelectorAll('table tbody').length >= 2);
  const rendered = await page.locator('table tbody').allInnerTexts();
  assert.ok(rendered.some(t => /1\s+0\s+0\s+1/.test(t)), `rref missing: ${rendered}`);
  assert.ok(rendered.some(t => /4\s+-?2\s+-?3\s+1|4\s+−2\s+−3\s+1/.test(t)), `adj missing: ${rendered}`);
  assert.deepEqual(errors, []);
  await page.screenshot({ path: process.env.SHOT || '/tmp/matrix.png' });
  console.log('matrix grid ok');
} finally {
  await browser.close();
}
