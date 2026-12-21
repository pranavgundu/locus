// Compare repeated JSON/WASM engine calls. Run before and after a rebuild on the same machine.
import { readFile, writeFile } from 'node:fs/promises';
import init, * as wasm from '../../src/wasm/locus_wasm.js';
const {engine}=wasm;
await init({ module_or_path: await readFile(new URL('../../src/wasm/locus_wasm_bg.wasm', import.meta.url)) });
const cases = {
  contour: { operation:'graph_source', id:'g', source:'sin(x)+sin(y)=sin(x*y)', viewport:{x_min:-10,x_max:10,y_min:-10,y_max:10} },
  integration: { operation:'integrate_advanced', expression:'sin(150x)*exp(-x*x)', variable:'x', bounds:[{kind:'finite',value:-3},{kind:'finite',value:4}] },
  accumulation: { operation:'accumulate', expression:'sin(x)*x^2', variable:'x', start:{kind:'finite',value:0}, points:Array.from({length:1000},(_,i)=>i/100) },
  labels: { operation:'point_labels', label:{anchor:{x:0,y:0},text:'P{n}: {x:.2f}, {y:.2f}'}, value:{type:'list',value:Array.from({length:500},(_,i)=>({type:'point',value:[i/10,Math.sin(i)]}))}, context:{variables:{data:{type:'list',value:Array.from({length:5000},(_,i)=>({type:'number',value:i}))}} } },
};
// Cross-cutting workloads: response serialization, numerical iteration, and
// repeated sampling of a document with a large unrelated dataset.
const numbers=values=>({type:'list',value:values.map(value=>({type:'number',value}))});
cases.large_response={operation:'evaluate',source:'[1...50000]'};
cases.ode={operation:'ode',equations:[{variable:'y',derivative:'sin(t)-0.1*y',initial:1}],start:0,end:50,max_step:.005};
const xs=Array.from({length:200},(_,i)=>i/40),ys=xs.map(x=>2.5*Math.exp(-.7*x)+.4);
cases.nonlinear={operation:'regression_source',request:{source:'y_1~a*exp(-b*x_1)+c',context:{variables:{x_1:numbers(xs),y_1:numbers(ys)}},initial:[{name:'a',value:2},{name:'b',value:.5},{name:'c',value:0}]}};
cases.field={operation:'field',dx:'sin(x*y)',dy:'cos(x-y)',density:100,viewport:{x_min:-10,x_max:10,y_min:-10,y_max:10}};
const prepared=JSON.parse(engine(JSON.stringify({operation:'prepare_scene',document:{hidden_graphs:['data'],expressions:[{id:'data',source:'a=[1...20000]'},...Array.from({length:12},(_,i)=>({id:'g'+i,source:`y=${i+1}x`}))]}})));
const ids=prepared.graphs.map(g=>g.id);
const selected={...prepared,rows:prepared.rows.filter(r=>ids.includes(r.id))};
cases.prepared_scene={operation:'sample_scene',prepared:selected,viewport:{x_min:-10,x_max:10,y_min:-10,y_max:10},options:{samples:600,discontinuity_threshold:8,contour_resolution:32}};
// Groups of equations: scene preparation and sampling as the row count grows.
// Families share structure (`y=k*sin(x)`), as slider and list-driven documents do.
const families = {
  lines: k => `y=${k}x+${k}`,
  waves: k => `y=${1 + (k % 5)}*sin(${1 + (k % 9)}x)+${k % 11}`,
  circles: k => `(x-${k % 7})^2+(y-${k % 5})^2=${1 + (k % 4)}`,
};
const groupViewport = { x_min: -10, x_max: 10, y_min: -10, y_max: 10 };
const groupOptions = { samples: 600, discontinuity_threshold: 8, contour_resolution: 32 };
for (const [family, source] of Object.entries(families)) {
  for (const n of [10, 100, 500]) {
    const document = { expressions: Array.from({ length: n }, (_, i) => ({ id: 'g' + i, source: source(i + 1) })) };
    const prepare = JSON.stringify({ operation: 'prepare_scene', document });
    cases[`group_prepare_${family}_${n}`] = JSON.parse(prepare);
    const prepared = JSON.parse(engine(prepare));
    cases[`group_sample_${family}_${n}`] = { operation: 'sample_scene', prepared, viewport: groupViewport, options: groupOptions };
  }
}
const output = [];
for (const [name,request] of Object.entries(cases)) {
  const encoded = JSON.stringify(request);
  const run = () => JSON.parse(engine(encoded));
  if (process.env.BENCH_ONLY && !name.includes(process.env.BENCH_ONLY)) continue;
  try {
    run(); run();
    const times = Array.from({length:7},()=>{const start=performance.now();run();return performance.now()-start;}).sort((a,b)=>a-b);
    output.push({name,median_ms:Number(times[3].toFixed(3))});
  } catch (error) { output.push({name,error:String(error?.message ?? error)}); }
}
if(wasm.SceneSession) {
  const session=new wasm.SceneSession(JSON.stringify(prepared));
  try {
    const idsJson=JSON.stringify(ids), optionsJson=JSON.stringify(cases.prepared_scene.options);
    const run=()=>JSON.parse(session.sample(idsJson,-10,10,-10,10,optionsJson));run();run();
    const times=Array.from({length:7},()=>{const start=performance.now();run();return performance.now()-start;}).sort((a,b)=>a-b);
    output.push({name:'resident_scene',median_ms:Number(times[3].toFixed(3))});
  }finally{session.free();}
}
console.log(JSON.stringify(output,null,2));
if (process.argv[2]) await writeFile(process.argv[2],JSON.stringify(output,null,2)+'\n');
