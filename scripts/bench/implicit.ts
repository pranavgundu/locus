// Run after `bun run wasm`: WASM sampling plus CPU-side pointer lookup.
import { readFile } from "node:fs/promises";
import init, { engine } from "../../src/wasm/locus_wasm.js";
import { CurveIndex } from "../../src/graph/curve-index";
import type { GraphOutput, Pt } from "../../src/lib/types";

await init({ module_or_path: await readFile(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)) });
for (const source of ["sin(x)+sin(y)=sin(x*y)", "sin(1.3*x)+cos(.7*y)=sin(x*y+.2*x)"]) {
  for (const span of [10, 50, 200]) for(const prefer_implicit_shader of [false,true]) {
    const viewport = { x_min: -span, x_max: span, y_min: -span, y_max: span };
    const request=JSON.stringify({operation:"graph_source",id:"g",source,viewport,
      options:{samples:600,discontinuity_threshold:8,contour_resolution:100,prefer_implicit_shader}});
    engine(request);
    const timings:number[]=[];let graph:GraphOutput|null=null;
    for(let i=0;i<3;i++) {
      const start=performance.now();const serialized=engine(request);timings.push(performance.now()-start);
      graph=JSON.parse(serialized)[0] as GraphOutput;
    }
    timings.sort((a,b)=>a-b);
    console.log(JSON.stringify({source,span,path:prefer_implicit_shader?"shader":"contours",
      preparationMedianMs:+timings[1].toFixed(2),vertices:graph!.contours.reduce((n,p)=>n+p.length,0),
      shaderNodes:graph!.implicit_shader?.program.nodes,quality:graph!.quality}));
  }
}

// Dense, local segments resemble a refined implicit curve. The reference scan
// performs the same projection as the index, without spatial acceleration.
const paths = Array.from({ length: 100 }, (_, k) => Array.from({ length: 2001 }, (_, i) =>
  ({ x: -10 + i * 0.01, y: -10 + k * 0.2 + 0.05 * Math.sin(i * 0.1) })));
const bounds = { x_min: -10, x_max: 10, y_min: -10, y_max: 10 };
const started = performance.now();
const index = new CurveIndex([{ id: "g", owner: "g", paths }], bounds);
const buildMs = performance.now() - started;
const queries = Array.from({ length: 200 }, (_, i) => ({ x: -9 + (i * 17 % 180) * 0.1, y: -9 + (i * 13 % 180) * 0.1 }));
const scan = (p: Pt) => {
  let best = 100;
  for (const path of paths) for (let i = 1; i < path.length; i++) {
    const a = path[i - 1], b = path[i], ax = (a.x - p.x) * 100, ay = (a.y - p.y) * 100;
    const dx = (b.x - a.x) * 100, dy = (b.y - a.y) * 100;
    const t = Math.max(0, Math.min(1, -(ax * dx + ay * dy) / (dx * dx + dy * dy)));
    best = Math.min(best, (ax + t * dx) ** 2 + (ay + t * dy) ** 2);
  }
  return best;
};
for (const p of queries.slice(0, 10)) { index.nearest(p, 100, 100, 10); scan(p); }
let start = performance.now();
const reference = queries.map(scan);
const scanMs = (performance.now() - start) / queries.length;
start = performance.now();
const indexed = queries.map(p => index.nearest(p, 100, 100, 10));
const indexedMs = (performance.now() - start) / queries.length;
for (let i = 0; i < queries.length; i++) {
  if (Math.abs((indexed[i]?.d ?? 10) ** 2 - reference[i]) > 1e-8) throw new Error("Indexed picking disagrees with full scan");
}
console.log(JSON.stringify({ segments: 200000, indexBuildMs: +buildMs.toFixed(2), scanPerPointerMs: +scanMs.toFixed(3), indexedPerPointerMs: +indexedMs.toFixed(3), speedup: +(scanMs / indexedMs).toFixed(1) }));
