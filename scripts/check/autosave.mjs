import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5197';
const key = 'locus:autosave:v1';
const title = 'Saved in the first tab';
// A real 16×16 AVIF, so the upload exercises Chromium's image decoder.
const avif = Buffer.from('AAAAHGZ0eXBhdmlmAAAAAG1pZjFhdmlmbWlhZgAAANZtZXRhAAAAAAAAACFoZGxyAAAAAAAAAABwaWN0AAAAAAAAAAAAAAAAAAAAACJpbG9jAAAAAERAAAEAAQAAAAAA+gABAAAAAAAAACkAAAAjaWluZgAAAAAAAQAAABVpbmZlAgAAAAABAABhdjAxAAAAAA5waXRtAAAAAAABAAAAVmlwcnAAAAA4aXBjbwAAAAxhdjFDgUBsAAAAABRpc3BlAAAAAAAAABAAAAAQAAAAEHBpeGkAAAAAAwwMDAAAABZpcG1hAAAAAAAAAAEAAQOBAgMAAAAxbWRhdBIACglYDP/a0BDQbhAyGhlHh4YhiaaaZoAAAHWFXNLkvhPBEnhK/QMM', 'base64');
const findTitle = page => page.getByRole('textbox', { name: 'Graph title' });
const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext();
  const first = await context.newPage();
  const second = await context.newPage();
  await first.goto(url);
  await second.goto(url);
  await findTitle(second).waitFor();

  await first.bringToFront();
  await findTitle(first).fill(title);
  await first.waitForFunction(({ key, title }) => JSON.parse(sessionStorage.getItem(key))?.title === title, { key, title }, { polling: 100 });
  await findTitle(second).fill('Second tab');
  await second.waitForFunction(key => JSON.parse(sessionStorage.getItem(key))?.title === 'Second tab', key, { polling: 100 });
  await first.reload();
  await second.reload();
  assert.equal(await findTitle(first).inputValue(), title);
  assert.equal(await findTitle(second).inputValue(), 'Second tab');
  console.log('PASS LOC-046: each tab keeps its own graph across a reload');

  await first.locator('input[type=file][accept="image/*"]').setInputFiles({ name: 'picture.avif', mimeType: 'image/avif', buffer: avif });
  await first.waitForFunction(key => JSON.parse(sessionStorage.getItem(key))?.rows.some(row => row.kind === 'image'), key);
  await first.reload();
  assert.equal(await findTitle(first).inputValue(), title);
  await first.waitForFunction(() => [...document.images].some(image => image.complete && image.naturalWidth === 16 && image.naturalHeight === 16));
  console.log('PASS LOC-047: uploading an AVIF restores both the document and the image');

  // About 8 MB of pictures: more than session storage holds, so the graph goes to IndexedDB.
  const add = (page, count) => page.evaluate(async count => {
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
    const { useGraph } = await import(loaded('/src/state/store.ts'));
    const picture = i => ({ id: `big${useGraph.getState().rows.length}-${i}`, kind: 'image', src: `data:image/png;base64,${'A'.repeat(1.3e6)}`, name: 'Big', center: '(0,0)', width: '1', height: '1', angle: '0', opacity: '1', hidden: true });
    useGraph.getState().commit(s => ({ rows: [...s.rows, ...Array.from({ length: count }, (_, i) => picture(i))] }));
  }, count);
  const bigRows = page => page.locator('input[aria-label="Image name"]').evaluateAll(inputs => inputs.filter(i => i.value === 'Big').length);
  await add(second, 6);
  await second.waitForFunction(() => sessionStorage.getItem('locus:draft:v1') !== null);
  await second.waitForTimeout(1000);
  await second.reload();
  await findTitle(second).waitFor();
  assert.equal(await bigRows(second), 6);
  assert.equal(await second.locator('aside [role=alert]').count(), 0);
  // Leaving before the write has landed asks first, and going ahead still keeps the edit.
  second.on('dialog', dialog => { void dialog.accept(); });
  await add(second, 1);
  await second.reload();
  await findTitle(second).waitFor();
  assert.equal(await bigRows(second), 7);
  console.log('PASS a graph too big for session storage survives a reload, even one straight after an edit');
} finally {
  await browser.close();
}
