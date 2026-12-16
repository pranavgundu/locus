// `node scripts/bench/load.mjs [dist-dir] [runs]` - first-load cost of a production build (default dist/).
// Serves the build from memory-less localhost (no network latency, no compression, so transfer is not
// measured), opens it cold in Chromium N times (fresh context each, CPU throttled 4x like a mid phone
// when LOCUS_THROTTLE=4) and prints medians: first contentful paint, `[data-plot]` present (the app
// is drawn), bytes of script/wasm fetched before then, and main-thread script time (CDP ScriptDuration).
// Not part of CI; see .github/workflows/bench.yml.
import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, resolve } from 'node:path';
import { chromium } from 'playwright';

const dist = resolve(process.argv[2] || 'dist');
const runs = Number(process.argv[3] || 7);
const throttle = Number(process.env.LOCUS_THROTTLE || 1);
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.woff2': 'font/woff2', '.json': 'application/json', '.svg': 'image/svg+xml' };
const server = createServer(async (req, res) => {
  let path = join(dist, decodeURIComponent(new URL(req.url, 'http://x').pathname));
  try { if ((await stat(path)).isDirectory()) path = join(path, 'index.html'); } catch {}
  try { res.writeHead(200, { 'content-type': types[extname(path)] || 'application/octet-stream' }); res.end(await readFile(path)); }
  catch { res.writeHead(404); res.end(); }
});
await new Promise(r => server.listen(0, '127.0.0.1', r));
const url = `http://127.0.0.1:${server.address().port}/`;
const browser = await chromium.launch();
const median = a => [...a].sort((x, y) => x - y)[a.length >> 1];
const samples = { fcp: [], drawn: [], script: [], jsKB: [], wasmKB: [] };
try {
  for (let i = 0; i < runs + 1; i++) {
    const context = await browser.newContext();
    const page = await context.newPage();
    const cdp = await context.newCDPSession(page);
    await cdp.send('Performance.enable');
    if (throttle > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: throttle });
    await page.goto(url, { waitUntil: 'commit' });
    await page.waitForSelector('[data-plot]', { timeout: 60_000 });
    const timing = await page.evaluate(() => ({
      fcp: performance.getEntriesByName('first-contentful-paint')[0]?.startTime ?? NaN,
      drawn: performance.now(),
      resources: performance.getEntriesByType('resource').map(e => ({ n: e.name, b: e.encodedBodySize })),
    }));
    const metrics = Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map(m => [m.name, m.value]));
    if (i > 0) { // run 0 warms the OS file cache and the browser binary
      samples.fcp.push(timing.fcp); samples.drawn.push(timing.drawn); samples.script.push(metrics.ScriptDuration * 1000);
      samples.jsKB.push(timing.resources.filter(r => r.n.endsWith('.js')).reduce((s, r) => s + r.b, 0) / 1024);
      samples.wasmKB.push(timing.resources.filter(r => r.n.endsWith('.wasm')).reduce((s, r) => s + r.b, 0) / 1024);
    }
    await context.close();
  }
  const out = { dist, runs, cpuThrottle: throttle };
  for (const [k, v] of Object.entries(samples)) out[k] = { median: +median(v).toFixed(1), min: +Math.min(...v).toFixed(1), max: +Math.max(...v).toFixed(1) };
  console.log(JSON.stringify(out));
} finally { await browser.close(); server.close(); }
