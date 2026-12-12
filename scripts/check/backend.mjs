import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
// LOCUS_WASM=simd runs the contract against the SIMD build (src/wasm-simd).
const wasmDir = process.env.LOCUS_WASM === 'simd' ? 'wasm-simd' : 'wasm';
const { default: init, engine } = await import(`../../src/${wasmDir}/locus_wasm.js`);
await init({ module_or_path: await readFile(new URL(`../../src/${wasmDir}/locus_wasm_bg.wasm`, import.meta.url)) });
const call = request => JSON.parse(engine(JSON.stringify(request)));
const number = (source, expected) => {
  const value = call({ operation: 'evaluate', source });
  assert.equal(value.type, 'number');
  assert.ok(Math.abs(value.value - expected) < 1e-9, `${source}: ${value.value}`);
};
number('2^3+1', 9);
number('-2^2', -4);
number('var([1,2,3])', 1);
number('speed_at((t^2,3t),t,2)', 5);
number('rank(identity(64))', 64);
number('normaldist([0,0],matrix([[1,0],[0,1]])).pdf([0,0])', 1/(2*Math.PI));
assert.equal(call({ operation:'evaluate',source:'normaldist().sample()' }).type, 'number');
assert.equal(call({ operation:'evaluate',source:'normaldist().sample(1)' }).value.length, 1);
assert.equal(call({ operation:'evaluate',source:'integral((t,t^2),t,0,1)' }).type, 'point');
number('m/n+m with m=10,n=2', 15);
number('(-8)^(1/3)', -2);
number('|-3|', 3);
assert.deepEqual(call({ operation:'evaluate',source:'[10,20,30,40][2...]' }).value.map(n=>n.value),[20,30,40]);
assert.equal(call({ operation:'evaluate',source:"f''(2)",context:{functions:{f:{parameters:['t'],body:'t^3'}}} }).value,12);
assert.equal(call({ operation: 'evaluate', source: 'sqrt(-1)' }).type, 'undefined');
// Nesting is bounded by the engine stack (crates/core/src/expression/limits.rs):
// deep but reasonable nesting evaluates, and past the limit it is a controlled error.
number('('.repeat(200) + '1' + ')'.repeat(200), 1);
assert.throws(() => call({ operation: 'evaluate', source: '('.repeat(5000) + '1' + ')'.repeat(5000) }),
  (error) => typeof error === 'string');
try {
  call({ operation: 'evaluate', source: 'f(1)', context: { functions: { f: { parameters: ['x'], body: 'f(x)' } } } });
  assert.fail('Recursive cycle should return a controlled error');
} catch (error) {
  assert.equal(typeof error, 'string', `Expected a backend error, received a WASM/runtime failure: ${error}`);
}
const complex = call({ operation: 'evaluate', source: 'sqrt(-1)', context: { complex_mode: true } });
assert.equal(complex.type, 'complex');
assert.ok(Math.abs(complex.value[0]) < 1e-9 && Math.abs(complex.value[1]-1) < 1e-9);
assert.equal(call({ operation: 'matrix', matrix: [[0,2],[1,3]], action: { type: 'determinant' } }), -2);
const table = call({ operation: 'table_import', source: '0,1\n,2\n2,3' })[0];
const computed = call({ operation: 'table_compute', table, name: 'double', expression: '2c_1' });
assert.deepEqual(computed.columns[2].values, [0,null,4]);
const graph = call({ operation: 'graph_source', id: 'g', source: 'y=x^2{0<x<1}', viewport: { x_min:-2,x_max:2,y_min:-2,y_max:2 }, options: { samples:101,discontinuity_threshold:8,contour_resolution:20 } });
assert.ok(graph[0].segments.flat().length > 10);
assert.ok(graph[0].segments.flat().every(p => p.x > 0 && p.x < 1));
const tone = call({ operation:'tone',frequency:6600,gain:1 });
assert.equal(tone.gain,0.1);
const injectedTone=call({ operation:'evaluate', source:'t', context:{variables:{t:{type:'tone',value:{frequency:6600,gain:100}}}} });
assert.equal(injectedTone.value.gain,0.1);
const colors=call({ operation:'evaluate',source:'hsv([0,120,240],1,1)' });
assert.equal(colors.type,'list');assert.equal(colors.value.length,3);
const generalEigen = call({ operation:'evaluate',source:'eigenvectors_general([[0,-1],[1,0]])' });
assert.equal(generalEigen.type,'list');
assert.ok(generalEigen.value.every(column => column.type === 'list' && column.value.every(component => ['complex','number'].includes(component.type))));
assert.ok(generalEigen.value.flatMap(column => column.value).some(component => component.type === 'complex' && Math.abs(component.value[1]) > 0.5));

const color = call({ operation:'color',model:'rgb',channels:[255,0,0],opacity:1 });
assert.deepEqual(color,{r:1,g:0,b:0,a:1});
const normal = call({ operation:'statistics',request:{ operation:'distribution',distribution:{normal:{mean:0,std_dev:1}},function:'cdf',value:0 } });
assert.ok(Math.abs(normal-0.5)<1e-6);
const integral = call({ operation:'integrate_advanced',expression:'exp(-t)',variable:'t',bounds:[{kind:'finite',value:0},{kind:'positive_infinity'}] });
assert.ok(Math.abs(integral.value-1)<1e-8);
assert.throws(()=>call({ operation:'integrate_advanced',expression:'x',variable:'x',bounds:[{kind:'negative_infinity'},{kind:'positive_infinity'}] }));
const list = values=>({type:'list',value:values.map(value=>value===null?{type:'undefined'}:{type:'number',value})});
const regression = call({operation:'regression_source',request:{source:'y~m*x+b',context:{variables:{x:list([0,null,1,2]),y:list([1,100,3,5])}}}});
assert.deepEqual(regression.row_indices,[1,3,4]);
assert.equal(regression.predictions[1],null);
assert.ok(Math.abs(regression.context.variables.m.value-2)<1e-6);
console.log('WASM backend checks passed: expressions, limits, complex, matrices, tables, graphing, tone, colors, statistics, improper integration, source regression.');
const scene = call({
  operation: 'scene', latex: true,
  viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 10 },
  document: { expressions: [
    { id: 'a', source: 'a=2' },
    { id: 'f', source: 'y=a\\sin\\left(bx\\right)' },
    { id: 'c', source: 'x^2+y^2=25' },
  ] },
});
assert.deepEqual(scene.rows.find(r => r.id === 'f').missing, ['b']);
assert.equal(scene.rows.find(r => r.id === 'c').graph.contours.length, 1);
const solved = call({ operation: 'symbolic', action: 'solve', source: 'x^2-2=0' });
assert.deepEqual(solved.roots.map(r => r.exact), ['-sqrt(2)', 'sqrt(2)']);
const antiderivative = call({ operation: 'symbolic', action: 'antiderivative', source: 'x e^x' });
assert.ok(antiderivative.result.includes('exp(x)'), antiderivative.result);
const moved = call({ operation: 'evaluate', source: 'reflect((2,0),line((0,0),(1,1)))' });
assert.ok(Math.abs(moved.value[0]) < 1e-12 && Math.abs(moved.value[1] - 2) < 1e-12);
console.log('scene, symbolic and transform requests ok');
const ode = call({ operation: 'ode', equations: [{ variable: 'x', derivative: 'v', initial: 1 }, { variable: 'v', derivative: '-x', initial: 0 }], start: 0, end: Math.PI });
assert.ok(Math.abs(ode.states.x.at(-1) + 1) < 1e-6, `oscillator ${ode.states.x.at(-1)}`);
const slopes = call({ operation: 'field', dx: 'x*y', viewport: { x_min: -2, x_max: 2, y_min: -2, y_max: 2 }, density: 6 });
assert.equal(slopes.length, 36);
const image = call({ operation: 'domain_coloring', source: '(z^2-1)/(z^2+1)', viewport: { x_min: -2, x_max: 2, y_min: -2, y_max: 2 }, width: 16, height: 8 });
assert.equal(Buffer.from(image.rgba, 'base64').length, 16 * 8 * 4);
const rows = sources => sources.map((source, i) => ({ id: String(i), source }));
const fitted = call({ operation: 'document', document: { expressions: rows(['x_1=[1,2,3,4]', 'y_1=[3,5,7,9]', 'y_1~m x_1+b', 'm', 'w=3+4i', 'abs(w)', '[5,6,7,8][[5,6,7,8]>6]', 'mean(1,2,3)', '[1/0,2]']) } });
const value = i => fitted.rows[i].value;
assert.ok(Math.abs(value(3).value - 2) < 1e-6 && fitted.rows[2].regression.r_squared > 0.9999);
assert.equal(value(5).value, 5);
assert.deepEqual(value(6).value.map(v => v.value), [7, 8]);
assert.equal(value(7).value, 2);
assert.equal(value(8).value[0].type, 'undefined');
const viewport = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
const drawn = call({ operation: 'scene', document: { expressions: rows(['f(x)=x^3', "y=f'(x)", 'y=[1,2,3]x', '\\theta=1', 'y=\\int_0^x t dt', 'y=\\left\\{x<0:-x,x\\right\\}', 'x_1=[1,2,3]', 'y_1=[2,4,6]', 'y_1\\sim ax_1']) }, viewport, latex: true });
for (const i of [1, 2, 4, 5]) assert.ok(drawn.rows[i].graph?.segments.length > 0, `row ${i} has no curve`);
assert.ok(drawn.rows[3].graph?.contours.length > 0, 'theta=1 has no ray');
assert.ok(drawn.rows[8].graph?.segments.length > 0 && !drawn.rows[8].error, 'regression curve');
const shaded = call({ operation: 'scene', document: { expressions: rows(['y>x']) }, viewport });
assert.ok(shaded.rows[0].graph.inequality_mesh.length < 4000, `half-plane uses ${shaded.rows[0].graph.inequality_mesh.length} triangles`);
console.log('ode, fields, domain colouring, regressions, lists and parity graphs ok');
const calculusScene = call({ operation: 'scene', document: { expressions: rows(['antiderivative(x,x)']) }, viewport: { x_min:-2,x_max:2,y_min:-3,y_max:3 } });
assert.equal(calculusScene.rows[0].graph.segments.length, 5);
assert.ok(calculusScene.rows[0].graph.field_segments.length > 0);
const typedGraphScene = call({ operation:'scene', latex:true, document:{expressions:rows(['(\\cos(t),\\sin(t))\\,for\\,0\\le t\\le 2\\cdot pi','\\int x\\,dx','\\operatorname{slopefield}(x+y)','\\operatorname{gradient}(x^2+y^2)','\\operatorname{vectorfield}(y,-x)','(\\cos(t),\\sin(t),t)\\,for\\,0\\le t\\le 2\\cdot pi'])},viewport:{x_min:-4,x_max:4,y_min:-4,y_max:4} });
assert.ok(typedGraphScene.rows.every(row => !row.error), JSON.stringify(typedGraphScene.rows.map(row => row.error)));
assert.ok(typedGraphScene.rows[0].graph.segments.length > 0);
assert.equal(typedGraphScene.rows[1].graph.segments.length,5);
assert.ok(typedGraphScene.rows.slice(2,5).every(row => row.graph.field_segments.length > 0));
assert.ok(typedGraphScene.rows[5].graph.space_segments.length > 0);
const greekScene = call({ operation: 'scene', latex: true, document: { expressions: rows(['\\Gamma=2','y=\\Gamma x','Ω=3','z=Ωx']) }, viewport });
assert.ok(greekScene.rows.every(row => !row.error), JSON.stringify(greekScene.rows.map(row => row.error)));
console.log('large matrix, speed, multivariate normal, general eigenvectors, integral families and Greek LaTeX ok');

// Backend regressions shared by the native contracts and the shipped WASM.
number('2¹⁰', 1024);
number('2⁻³', 0.125);
number('derivative(nthroot(x,3),x) with x=-8', 1/12);
number('trace(derivative(matrix([[x^2,0],[0,x^3]]),x)) with x=2', 16);
number('normaldist(0,1).logpdf(100)', -5000-0.5*Math.log(2*Math.PI));
number('normaldist([0,0],identity(2)).logpdf([0,0])', -Math.log(2*Math.PI));
number('det(diag([1e200,1e200,1e-200,1e-200]))', 1);
for (const source of ['(-8)^(1e-20)', 'nthroot(-8,1e20)']) {
  let result;
  try { result=call({operation:'evaluate',source}); }
  catch (error) { assert.equal(typeof error,'string'); result={type:'undefined'}; }
  assert.equal(result.type,'undefined',`${source} must not round its exponent to zero`);
}
assert.deepEqual(call({operation:'evaluate',source:'normaldist().cdf([0,0])'}).value.map(v=>v.value),[0.5,0.5]);
const boundedGreek = call({operation:'graph_source',id:'greek-domain',source:'(cos(θ),sin(θ)) for 0≤θ≤2π',
  viewport:{x_min:-2,x_max:2,y_min:-2,y_max:2},options:{samples:8,discontinuity_threshold:8,contour_resolution:24}});
assert.ok(boundedGreek[0].segments.flat().length>32,'bounded curves must refine between coarse seeds');
const greekCalculus = call({operation:'scene',latex:true,viewport:{x_min:-2,x_max:2,y_min:-2,y_max:2},document:{expressions:[
  {id:'alpha',source:String.raw`\alpha=3`},
  {id:'partial',source:String.raw`\frac{\partial \alpha^2}{\partial \alpha}`},
  {id:'integral',source:String.raw`\int_0^1 \theta^2 d\theta`},
]}});
assert.equal(greekCalculus.rows[1].value?.value,6,JSON.stringify(greekCalculus.rows[1]));
assert.ok(Math.abs(greekCalculus.rows[2].value?.value-1/3)<1e-10,JSON.stringify(greekCalculus.rows[2]));
console.log('Backend contract checks passed: powers, Greek calculus/domains, adaptive curves, log densities, scaled determinants.');

// Screenshot regressions: domain boundaries must not truncate branches or hide roots.
const domainScene = call({ operation: 'scene', latex: true,
  document: { expressions: rows([String.raw`\int_0^{\frac{\pi}{x}}\frac{x\sin x}{\sin x+\cos x}dx`]) },
  viewport: { x_min: -33, x_max: 47, y_min: -17, y_max: 17 },
  options: { samples: 2400, discontinuity_threshold: 8, contour_resolution: 300 },
});
assert.equal(domainScene.rows[0].error, null);
const branches = domainScene.rows[0].graph.segments;
assert.equal(branches.length, 2);
assert.ok(branches[0].at(-1).y <= -17, 'integral left tail cut short');
assert.ok(branches[1][0].y >= 17, 'integral right tail cut short');
const domainRoot = call({ operation: 'scene', latex: true,
  document: { expressions: rows([String.raw`x^{\frac{1}{x}}=1`]) },
  viewport: { x_min: -1000, x_max: 6500, y_min: -1500, y_max: 1500 },
}).rows[0].graph.contours;
assert.equal(domainRoot.length, 1);
assert.ok(domainRoot[0].every(p => Math.abs(p.x - 1) < 1e-7));
assert.equal(Math.min(...domainRoot[0].map(p => p.y)), -1500);
assert.equal(Math.max(...domainRoot[0].map(p => p.y)), 1500);
console.log('Domain-edge branches and zoomed-out implicit roots ok');

for (const source of ['y=integral(sqrt(t),t,0,x)', 'y=integral(1/t,t,1,x)', 'y=integral(1/(t-1),t,0,x)']) {
  const row = call({ operation: 'scene', document: { expressions: rows([source]) }, viewport: { x_min: -2, x_max: 2, y_min: -4, y_max: 4 }, options: { samples: 101, discontinuity_threshold: 8, contour_resolution: 100 } }).rows[0];
  assert.equal(row.error, null, source);
  assert.ok(row.graph.segments.flat().length > 20, `${source}: defined branch missing`);
}
for (const source of ['y=x{0.1234<x<0.1235}', 'y=x{0.1234<y<0.1235}', 'y={0.1234<x<0.1235:x}', 'y=sqrt(0.00000001-(x-0.12345)^2)']) {
  const row = call({ operation: 'scene', document: { expressions: rows([source]) }, viewport: { x_min: -10, x_max: 10, y_min: -1, y_max: 1 }, options: { samples: 64, discontinuity_threshold: 8, contour_resolution: 100 } }).rows[0];
  assert.equal(row.error, null, source);
  assert.equal(row.graph.segments.length, 1, `${source}: narrow domain missing`);
}
const coarseRoot = call({ operation: 'scene', document: { expressions: rows(['x^(1/x)=1']) }, viewport: { x_min: -1000, x_max: 6500, y_min: -1500, y_max: 1500 }, options: { samples: 101, discontinuity_threshold: 8, contour_resolution: 100 } }).rows[0].graph;
assert.equal(coarseRoot.contours.length, 1);
assert.ok(coarseRoot.contours[0].every(p => Math.abs(p.x - 1) < 1e-7));
console.log('Integral domain holes, narrow branches, and roots across undefined intervals ok');
