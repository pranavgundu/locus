// Run after `bun run wasm`. Measures the complete JSON/WASM scene round trip.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import init, { engine } from '../../src/wasm/locus_wasm.js';
await init({ module_or_path: await readFile(new URL('../../src/wasm/locus_wasm_bg.wasm', import.meta.url)) });
const scene = span => {
  const request = JSON.stringify({ operation: 'scene', latex: true,
    document: { expressions: [{ id: 't', source: '\\tan\\left(35.6x\\right)=0' }] },
    viewport: { x_min: -span, x_max: span, y_min: -span, y_max: span } });
  const start = performance.now();
  const output = engine(request);
  const result = JSON.parse(output);
  const ms = performance.now() - start;
  const row = result.rows[0];
  assert.equal(row.error, null);
  assert.equal(row.graph.contours.length, 0);
  assert.equal(row.graph.periodic_lines.length, 1);
  const family = row.graph.periodic_lines[0];
  assert.equal(family.axis, 'x');
  assert.equal(family.offset, 0);
  assert.ok(Math.abs(family.spacing - Math.PI / 35.6) < 1e-14);
  return { ms, bytes: output.length };
};
// High sampling must not inflate proven affine geometry or its JSON payload.
console.log('Straight line, 10,000 requested samples:');
for (const span of [10, 1e6, 1e12]) {
  const request = JSON.stringify({ operation: 'scene', latex: true,
    document: { expressions: [{ id: 'line', source: 'y=2x+1' }] },
    viewport: { x_min: -span, x_max: span, y_min: -span, y_max: span },
    options: { samples: 10000, discontinuity_threshold: 8, contour_resolution: 32 } });
  const times = [];
  let output;
  for (let i = 0; i < 120; i++) {
    const start = performance.now();
    output = engine(request);
    const result = JSON.parse(output);
    const ms = performance.now() - start;
    assert.equal(result.rows[0].error, null);
    assert.equal(result.rows[0].graph.segments.flat().length, 2);
    if (i >= 20) times.push(ms);
  }
  times.sort((a, b) => a - b);
  console.log(`±${String(span).padEnd(14)} median ${times[50].toFixed(3)} ms  p95 ${times[95].toFixed(3)} ms  ${output.length} bytes`);
}
console.log('Dense periodic roots:');
for (let i = 0; i < 20; i++) scene(10);
for (const span of [10, 100, 1000, 1e6, 1e12]) {
  const samples = Array.from({ length: 100 }, () => scene(span));
  const times = samples.map(s => s.ms).sort((a, b) => a - b);
  console.log(`±${String(span).padEnd(14)} median ${times[50].toFixed(3)} ms  p95 ${times[95].toFixed(3)} ms  ${samples[0].bytes} bytes`);
}
