// Direct WASM resident-session and streaming boundary contracts.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
// LOCUS_WASM=simd runs the contract against the SIMD build (src/wasm-simd).
const wasmDir=process.env.LOCUS_WASM==='simd'?'wasm-simd':'wasm';
const {default:init,engine,SceneSession}=await import(`../../src/${wasmDir}/locus_wasm.js`);
await init({module_or_path:await readFile(new URL(`../../src/${wasmDir}/locus_wasm_bg.wasm`,import.meta.url))});
const call=r=>JSON.parse(engine(JSON.stringify(r)));
const document={angle_mode:'degrees',hidden_graphs:['data'],expressions:[
 {id:'data',source:'a=[1...4000]'}, {id:'slider',source:'k=2'},
 {id:'fn',source:'f(t)=k*sin(t)'}, {id:'g',source:'y=f(x)+a[1]'},
 {id:'circle',source:'x^2+y^2=k^2'}, {id:'bad',source:'y=missing(x)'},
]};
const prepared=call({operation:'prepare_scene',document});
const session=new SceneSession(JSON.stringify(prepared));
const ids=['bad','g','circle','g','unknown'];
const selected={...prepared,rows:prepared.rows.filter(r=>ids.includes(r.id)),graphs:prepared.graphs.filter(g=>ids.includes(g.id))};
let comparisons=0;
try {
 for(const options of [{},{samples:32,prefer_implicit_shader:false},{samples:32,prefer_implicit_shader:true}]) for(const span of [5,10,2,5]) {
  const viewport={x_min:-span,x_max:span,y_min:-span,y_max:span};
  const expected=call({operation:'sample_scene',prepared:selected,viewport,options});
  const actual=JSON.parse(session.sample(JSON.stringify(ids),-span,span,-span,span,JSON.stringify(options)));
  assert.deepEqual(actual,expected);comparisons++;
 }
 assert.deepEqual(JSON.parse(session.sample('[]',-1,1,-1,1,'{}')),{rows:[]});
 assert.throws(()=>session.sample('invalid',-1,1,-1,1,'{}'));
 assert.throws(()=>session.sample('[]',-1e308,1e308,-1,1,'{}'));
 const invalid=JSON.parse(session.sample('["g"]',-2,2,-2,2,'{"samples":0}'));
 assert.match(invalid.rows[0].error,/samples/);
}finally{session.free();}
assert.equal(call({operation:'prepare_scene',document:{expressions:[{id:'c',source:'(t,t^2) for 0<=t<=1'}]}}).fallback,true);
const curve=call({operation:'scene',document:{expressions:[{id:'c',source:'(t,t^2) for 0<=t<=1'}]},viewport:{x_min:-2,x_max:2,y_min:-2,y_max:2}});
assert.ok(curve.rows[0].graph.segments.length);
console.log(`PASS: ${comparisons} resident/reference comparisons, selection/order, context preservation, invalid controls, and continuous-domain routing`);
