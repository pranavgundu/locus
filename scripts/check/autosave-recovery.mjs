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
  const stale = await context.newPage();
  await first.goto(url);
  await stale.goto(url);
  await findTitle(stale).waitFor();

  await first.bringToFront();
  await findTitle(first).fill(title);
  await first.waitForFunction(({ key, title }) => JSON.parse(localStorage.getItem(key))?.title === title, { key, title }, { polling: 100 });
  // Navigate away rather than close the target: this deterministically exercises
  // pagehide in Chromium, which may skip it when an automation target is closed.
  await stale.evaluate(() => addEventListener('pagehide', () => localStorage.setItem('locus:test:pagehide', 'yes'), { once: true }));
  await stale.goto('about:blank');
  assert.equal(await first.evaluate(() => localStorage.getItem('locus:test:pagehide')), 'yes');
  assert.equal(await first.evaluate(key => JSON.parse(localStorage.getItem(key)).title, key), title);
  await first.reload();
  assert.equal(await findTitle(first).inputValue(), title);
  console.log('PASS LOC-046: leaving an unchanged tab preserves the newer autosave');

  await first.locator('input[type=file][accept="image/*"]').setInputFiles({ name: 'picture.avif', mimeType: 'image/avif', buffer: avif });
  await first.waitForFunction(key => JSON.parse(localStorage.getItem(key))?.rows.some(row => row.kind === 'image'), key);
  await first.reload();
  assert.equal(await findTitle(first).inputValue(), title);
  await first.waitForFunction(() => [...document.images].some(image => image.complete && image.naturalWidth === 16 && image.naturalHeight === 16));
  console.log('PASS LOC-047: uploading an AVIF restores both the document and the image');
} finally {
  await browser.close();
}
