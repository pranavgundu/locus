// The math editor's typesetting against KaTeX, a LaTeX implementation, over a corpus of a
// thousand-odd expressions (tests/harness/mathfield-corpus*.ts). Both are drawn on one page
// (tests/harness/mathfield-compare.html), photographed, and the ink of each side is measured
// from the pixels, so the numbers are what a person sees and do not depend on the engine's DOM.
//
// A row is flagged when its width differs by more than 8% (and 0.12em) or its height above or
// below the baseline by more than 0.16em. The check fails if more than FLAG_BUDGET rows are
// flagged. Run: LOCUS_URL=http://localhost:1420 node scripts/check/mathfield-vs-katex.mjs [chromium|webkit|all] [category]
import { chromium, webkit } from 'playwright';
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5199';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5199', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const which = process.argv[2] ?? 'chromium';
const only = process.argv[3];
const SIZE = 40, DPR = 2;
// Known differences from KaTeX that stay: the radical sign (the font's own sizes reach lower than KaTeX's
// stretched one), accents the editor does not draw (\vec), the font's integral, primes after subscripts.
// About 55 rows per engine at the time of writing; the budget is a ceiling against regressions.
const FLAG_BUDGET = Number(process.env.FLAG_BUDGET ?? 70);
const engines = which === 'all' ? [['chromium', chromium], ['webkit', webkit]] : [[which, which === 'webkit' ? webkit : chromium]];
const installed = engine => { try { return existsSync(engine.executablePath()); } catch { return false; } };

/** Runs in the page: the ink box of a screenshot region, measured from the pixels. */
const measure = async ({ png, regions, DPR }) => {
  const blob = await (await fetch('data:image/png;base64,' + png)).blob();
  const bitmap = await createImageBitmap(blob);
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.drawImage(bitmap, 0, 0);
  return regions.map(({ x, y, w, h, base }) => {
    const [px, py, pw, ph] = [x, y, w, h].map(v => Math.max(0, Math.round(v)));
    const data = context.getImageData(px, py, Math.min(pw, bitmap.width - px), Math.min(ph, bitmap.height - py));
    let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity;
    for (let j = 0; j < data.height; j++) {
      for (let i = 0; i < data.width; i++) {
        const k = (j * data.width + i) * 4;
        // Dark, opaque ink on a white page.
        if (data.data[k + 3] > 100 && data.data[k] + data.data[k + 1] + data.data[k + 2] < 330) {
          if (i < left) left = i;
          if (i > right) right = i;
          if (j < top) top = j;
          if (j > bottom) bottom = j;
        }
      }
    }
    if (right < 0) return null;
    return { w: (right - left + 1) / DPR, top: (base - (py + top)) / DPR, bottom: (py + bottom + 1 - base) / DPR, left: (px + left) / DPR };
  });
};

const results = [];
try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  for (const [name, engine] of engines) {
    if (which === 'all' && !installed(engine)) { console.log(`${name}: not installed (npx playwright install ${name}); skipped`); continue; }
    const browser = await engine.launch();
    const page = await browser.newPage({ viewport: { width: 1500, height: 900 }, deviceScaleFactor: DPR });
    const errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    await page.goto(`${url}/tests/harness/mathfield-compare.html?size=${SIZE}${only ? `&cat=${only}` : ''}`, { timeout: 60_000 });
    await page.waitForSelector('body[data-done]', { timeout: 120_000 });
    await page.evaluate(() => document.fonts.ready);
    // The page is long; photograph it in slices so no single image is huge.
    const rows = await page.evaluate(() => Array.from(document.querySelectorAll('.cmp')).map(row => {
      const cells = row.querySelectorAll('.cell');
      const box = el => { const r = el.getBoundingClientRect(); return { x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height }; };
      const base = el => el.querySelector('.bl').getBoundingClientRect().bottom + scrollY;
      return { label: row.querySelector('small').textContent, ours: { ...box(cells[0]), base: base(cells[0]) }, ref: { ...box(cells[1]), base: base(cells[1]) } };
    }));
    const slice = 40;
    let seen = 0;
    for (let start = 0; start < rows.length; start += slice) {
      const group = rows.slice(start, start + slice);
      const top = Math.max(0, Math.min(...group.map(r => Math.min(r.ours.y, r.ref.y))) - 60);
      const bottom = Math.max(...group.map(r => Math.max(r.ours.y + r.ours.h, r.ref.y + r.ref.h))) + 60;
      const png = (await page.screenshot({ fullPage: true, clip: { x: 0, y: top, width: 1500, height: bottom - top } })).toString('base64');
      const regions = group.flatMap(r => [r.ours, r.ref].map(c => ({
        x: c.x * DPR, y: (c.y - top - 12) * DPR, w: c.w * DPR, h: (c.h + 24) * DPR, base: (c.base - top) * DPR,
      })));
      const boxes = await page.evaluate(measure, { png, regions, DPR });
      group.forEach((r, i) => {
        const ours = boxes[2 * i], ref = boxes[2 * i + 1];
        results.push({ engine: name, label: r.label, ours, ref });
        seen++;
      });
    }
    if (errors.length) console.log(`${name}: page errors: ${errors.join('; ')}`);
    await browser.close();
  }
} finally {
  server?.kill();
}

const flagged = [];
for (const r of results) {
  if (!r.ours || !r.ref) { flagged.push({ ...r, why: 'nothing drawn' }); continue; }
  const dw = (r.ours.w - r.ref.w) / SIZE, dt = (r.ours.top - r.ref.top) / SIZE, db = (r.ours.bottom - r.ref.bottom) / SIZE;
  r.d = { dw, dt, db, rel: (r.ours.w - r.ref.w) / r.ref.w };
  const why = [];
  if (Math.abs(dw) > 0.12 && Math.abs(r.d.rel) > 0.08) why.push(`width ${(r.d.rel * 100).toFixed(0)}%`);
  if (Math.abs(dt) > 0.16) why.push(`top ${dt.toFixed(2)}em`);
  if (Math.abs(db) > 0.16) why.push(`bottom ${db.toFixed(2)}em`);
  if (why.length) flagged.push({ ...r, why: why.join(', ') });
}
for (const f of flagged) console.log(`FLAG [${f.engine}] ${f.label}  ${f.why}`);
const rel = results.filter(r => r.d).map(r => Math.abs(r.d.rel)).sort((a, b) => a - b);
const perEngine = Math.max(1, ...engines.map(([n]) => flagged.filter(f => f.engine === n).length));
console.log(`\n${results.length} rows, ${flagged.length} flagged (at most ${perEngine} in one engine, budget ${FLAG_BUDGET}); median width difference ${(rel[rel.length >> 1] * 100).toFixed(1)}%, 90th percentile ${(rel[Math.floor(rel.length * 0.9)] * 100).toFixed(1)}%`);
process.exit(perEngine > FLAG_BUDGET ? 1 : 0);
