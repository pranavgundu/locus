// `node scripts/bench/scene-latency.mjs [baseline.wasm]`.
// Measures numerical work and JSON round trips, not GPU upload or display latency.
import { readFile } from 'node:fs/promises';
const currentPath = new URL('../../src/wasm/locus_wasm_bg.wasm', import.meta.url);
const load = async (path, name) => {
  const url = new URL('../../src/wasm/locus_wasm.js', import.meta.url);
  url.searchParams.set('instance', name);
  const module = await import(url.href);
  await module.default({ module_or_path: await readFile(path) });
  return request => JSON.parse(module.engine((typeof request === 'string' ? request : JSON.stringify(request))));
};
const current = await load(currentPath, 'current');
const baseline = process.argv[2] ? await load(process.argv[2], 'baseline') : null;
const cases = [
  ['circle', 'x^2+y^2=25', { x_min: -10, x_max: 10, y_min: -10, y_max: 10 }],
  ['oscillatory', 'sin(x)+sin(y)=sin(x*y)', { x_min: -10, x_max: 10, y_min: -10, y_max: 10 }],
  ['screenshot', 'sin(x)+sin(y)=sin(x*y)', { x_min: -50, x_max: 10, y_min: -5, y_max: 30 }],
  ['higher degree', '(x^2+y^2-1)^3-x^2*y^3=0', { x_min: -2, x_max: 2, y_min: -2, y_max: 2 }],
  ['nested functions', 'sin(3*x+cos(2*y))+cos(x*y)=0', { x_min: -10, x_max: 10, y_min: -10, y_max: 10 }],
];
const summarize = (ms, result) => {
  ms.sort((a, b) => a - b);
  const g = result[0];
  return { medianMs: +ms[4].toFixed(2), p90Ms: +ms[8].toFixed(2), quality: g.quality,
    vertices: g.contours.reduce((n, path) => n + path.length, 0) };
};
const measurePair = (request, previousRequest = request) => {
  const jobs = [[current, JSON.stringify(request)], ...(baseline ? [[baseline, JSON.stringify(previousRequest)]] : [])];
  // Warm both instances, then alternate order to limit JIT/CPU-order bias.
  for (let i = 0; i < 20; i++) for (const [call, encoded] of jobs) call(encoded);
  const times = jobs.map(() => []), results = [];
  for (let i = 0; i < 9; i++) {
    for (const j of i % 2 ? jobs.map((_, i) => i).reverse() : jobs.map((_, i) => i)) {
      const [call, encoded] = jobs[j], start = performance.now();
      results[j] = call(encoded); times[j].push(performance.now() - start);
    }
  }
  return times.map((ms, j) => summarize(ms, results[j]));
};
for (const [name, source, viewport] of cases) {
  const request = resolution => ({ operation: 'graph_source', id: 'g', source, viewport,
    options: { samples: 600, discontinuity_threshold: 8, contour_resolution: resolution } });
  const [sameResolution, previous] = measurePair(request(100));
  const [preview, oldPreview] = measurePair(request(32), request(64));
  console.log(JSON.stringify({ name, sameResolution, previous,
    numericalSpeedup: previous ? +(previous.medianMs / sameResolution.medianMs).toFixed(2) : undefined,
    preview, oldPreview,
    previewSpeedup: oldPreview ? +(oldPreview.medianMs / preview.medianMs).toFixed(2) : undefined }));
}
