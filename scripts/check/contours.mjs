import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import init, { engine } from '../../src/wasm/locus_wasm.js';

await init({ module_or_path: await readFile(new URL('../../src/wasm/locus_wasm_bg.wasm', import.meta.url)) });
const call = request => JSON.parse(engine(JSON.stringify(request)));
const source = 'sin(x)+sin(y)=sin(x*y)';
const viewport = { x_min:-10, x_max:10, y_min:-10, y_max:10 };
const start = performance.now();
const graph = call({ operation:'graph_source', id:'g', source, viewport })[0];
const milliseconds = performance.now()-start;
let vertices = 0, maxResidual = 0, interiorEnds = 0;
for (const path of graph.contours) {
  for (const point of path) {
    vertices++;
    maxResidual = Math.max(maxResidual, Math.abs(Math.sin(point.x)+Math.sin(point.y)-Math.sin(point.x*point.y)));
  }
  const a = path[0], b = path.at(-1);
  if (Math.hypot(a.x-b.x,a.y-b.y) > 1e-7) {
    interiorEnds += [a,b].filter(p => Math.abs(p.x)<9.999 && Math.abs(p.y)<9.999).length;
  }
}
assert.ok(vertices > 0);
assert.ok(maxResidual < 1e-6, `off-curve vertices: ${maxResidual}`);
assert.ok(interiorEnds < 16, `${interiorEnds} dangling interior endpoints`);
assert.equal(graph.quality, 'complete');
console.log(JSON.stringify({ source, milliseconds:Math.round(milliseconds), paths:graph.contours.length, vertices, maxResidual, interiorEnds },null,2));

const center = 1e12;
const translated = call({ operation:'graph_source', id:'far',
  source:'(x-1000000000000)^2+(y-1000000000000)^2=1',
  viewport:{x_min:center-2,x_max:center+2,y_min:center-2,y_max:center+2}
})[0];
assert.equal(translated.contours.length,1,'translated circle must remain connected');
console.log('WASM contour continuity and translated-coordinate checks passed.');
