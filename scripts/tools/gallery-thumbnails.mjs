// Renders a thumbnail of every gallery example (src/guide/examples.ts) for the guide, in the
// light and dark themes, as public/gallery/<id>-<theme>.webp. Rerun after changing an example:
//
//   node scripts/tools/gallery-thumbnails.mjs [id,id,...]
//
// Opens each example through the calculator's own `?example=` link on a Vite dev server
// (LOCUS_URL reuses a running one), waits for the scene to settle, and captures the graph.
// Needs Playwright Chromium and `cwebp` (brew install webp).
import { spawn, execFileSync } from 'node:child_process';
import { mkdir, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';

const root = new URL('../../', import.meta.url);
const out = new URL('public/gallery/', root);
const source = await readFile(new URL('src/guide/examples.ts', root), 'utf8');
const all = [...source.matchAll(/^ {4}id: "([a-z0-9-]+)",$/gm)].map(m => m[1]);
const ids = process.argv[2] ? process.argv[2].split(',') : all;
for (const id of ids) if (!all.includes(id)) throw new Error(`unknown example ${id}`);

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5199';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5199', '--strictPort', '--host', '127.0.0.1'],
  { cwd: root, stdio: 'ignore' });
const scratch = join(tmpdir(), `locus-gallery-${process.pid}`);
await mkdir(scratch, { recursive: true });
await mkdir(out, { recursive: true });

// The graph paper comes out 640×400 CSS pixels beside the expression list, captured at 2×:
// the most the app draws (its canvases cap at 2× pixel density), saved losslessly.
const viewport = { width: 1020, height: 446 };
const browser = await chromium.launch();
try {
  for (let attempt = 0; ; attempt++) {
    try { if ((await fetch(url, { signal: AbortSignal.timeout(1000) })).ok) break; } catch {}
    if (attempt > 120) throw new Error('Vite did not start');
    await new Promise(r => setTimeout(r, 250));
  }
  for (const id of ids) for (const theme of ['light', 'dark']) {
    const context = await browser.newContext({ viewport, deviceScaleFactor: 2, colorScheme: theme });
    await context.addInitScript(t => { try { localStorage.setItem('locus:theme', t); } catch {} }, theme);
    const page = await context.newPage();
    await page.goto(`${url}/?perf&example=${id}`);
    await page.waitForFunction(() => window.__locus, null, { timeout: 60000 });
    await page.waitForFunction(() => { const s = window.__locus.useScene.getState(); return s.result && !s.busy; }, null, { timeout: 60000 });
    const errors = await page.evaluate(() => [...window.__locus.useScene.getState().result.rows.values()].filter(r => r.error).map(r => r.error));
    if (errors.length) throw new Error(`${id}: ${errors.join('; ')}`);
    // The view controls belong to the app, not the picture.
    await page.addStyleTag({ content: '[data-plot] div:has(> button) { visibility: hidden !important; }' });
    await page.waitForTimeout(400);
    const png = join(scratch, `${id}-${theme}.png`);
    await page.locator('[data-plot]').screenshot({ path: png });
    const webp = new URL(`${id}-${theme}.webp`, out);
    execFileSync('cwebp', ['-quiet', '-lossless', '-z', '9', png, '-o', webp.pathname]);
    console.log(`${id}-${theme}.webp`);
    await context.close();
  }
} finally {
  await browser.close();
  server?.kill();
  await rm(scratch, { recursive: true, force: true });
}
