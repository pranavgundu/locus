// Real WebGL2 differential tests. Run after `bun run wasm`, with Vite running.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright';
// LOCUS_CHROME=1 runs real Chrome (hardware WebGL); the default is bundled Chromium (SwiftShader).
const browser=await chromium.launch(process.env.LOCUS_CHROME?{channel:'chrome',headless:true}:{headless:true});
const page=await browser.newPage();
try {
 await page.goto(process.env.LOCUS_URL||'http://127.0.0.1:1420');
 const result=await page.evaluate(async()=>{
  const wasm=await import('/src/wasm/locus_wasm.js');await wasm.default();
  const engine=r=>JSON.parse(wasm.engine(JSON.stringify(r)));
  const {Renderer2D}=await import('/src/graph/renderers/2d.ts');
  const {ExpressionShaderCache,PhaseAnchors}=await import('/src/graph/shaders/index.ts');
  const canvas=document.createElement('canvas');canvas.width=256;canvas.height=256;
  const gl=canvas.getContext('webgl2');if(!gl) throw Error('WebGL2 unavailable');
  const compile=(type,source)=>{const s=gl.createShader(type);gl.shaderSource(s,source);gl.compileShader(s);if(!gl.getShaderParameter(s,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(s)+'\n'+source);return s;};
  function gpu(program,points) {
   const vs=compile(gl.VERTEX_SHADER,`#version 300 es\nprecision highp float;\nlayout(location=0) in vec3 p;\nout vec4 result;\nout float valid;\n${program.prelude}\n${program.function}\nvoid main(){LsSample s=locus_eval(p);result=vec4(s.v,s.d);valid=s.ok?1.0:0.0;gl_Position=vec4(0.0);}`);
   const fs=compile(gl.FRAGMENT_SHADER,'#version 300 es\nprecision highp float;out vec4 c;void main(){c=vec4(0.0);}');
   const p=gl.createProgram();gl.attachShader(p,vs);gl.attachShader(p,fs);gl.transformFeedbackVaryings(p,['result','valid'],gl.INTERLEAVED_ATTRIBS);gl.linkProgram(p);
   if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(p));
   gl.useProgram(p);
   gl.uniform3f(gl.getUniformLocation(p,'ls_center'),0,0,0);
   if(program.constants?.length) {
    const packed=new Float32Array(Math.ceil(program.constants.length/4)*4);packed.set(program.constants);
    gl.uniform4fv(gl.getUniformLocation(p,'ls_constants[0]'),packed);
   }
   if(program.phases.length) gl.uniform4fv(gl.getUniformLocation(p,'ls_phases[0]'),new PhaseAnchors(program).update([0,0,0]));
   const vao=gl.createVertexArray();gl.bindVertexArray(vao);
   const input=gl.createBuffer();gl.bindBuffer(gl.ARRAY_BUFFER,input);gl.bufferData(gl.ARRAY_BUFFER,new Float32Array(points.flat()),gl.STATIC_DRAW);
   gl.enableVertexAttribArray(0);gl.vertexAttribPointer(0,3,gl.FLOAT,false,0,0);
   const output=gl.createBuffer();gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER,output);gl.bufferData(gl.TRANSFORM_FEEDBACK_BUFFER,points.length*20,gl.STREAM_READ);
   const feedback=gl.createTransformFeedback();gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK,feedback);gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER,0,output);
   gl.enable(gl.RASTERIZER_DISCARD);gl.beginTransformFeedback(gl.POINTS);gl.drawArrays(gl.POINTS,0,points.length);gl.endTransformFeedback();gl.disable(gl.RASTERIZER_DISCARD);
   const data=new Float32Array(points.length*5);gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER,0,data);
   gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK,null);gl.bindVertexArray(null);
   gl.deleteTransformFeedback(feedback);gl.deleteBuffer(input);gl.deleteBuffer(output);gl.deleteVertexArray(vao);gl.deleteProgram(p);gl.deleteShader(vs);gl.deleteShader(fs);
   return data;
  }
  const sources=[
   'x','-x','x+y*z','x/(y-1)','x%3','mod(x,-3)','x^2','x^3-x','x^(1/3)','x^(2/3)','x^0.5','2^x',
   'nthroot(x,3)','nthroot(x,-3)','sqrt(x)','cbrt(x)','abs(x)','sign(x)','floor(x)','ceil(x)','round(x)','round(x,2)','trunc(x)',
   'sin(x)','cos(x)','tan(x)','csc(x)','sec(x)','cot(x)','asin(x)','acos(x)','atan(x)','acsc(x)','asec(x)','acot(x)',
   'sinh(x)','cosh(x)','tanh(x)','asinh(x)','acosh(x)','atanh(x)','csch(x)','sech(x)','coth(x)',
   'exp(x)','ln(x)','log(x)','log2(x)','log(x,3)','atan2(x,y)','min(x,y,z)','max(x,y,z)',
   '{x>0:ln(x),sqrt(-x)}','{x>0:1}','{x>0 and ln(x)>1:1,0}','{x<0 or ln(x)>1:1,0}',
   '{1<x<3:1,0}','{x=2:1,0}','if(x>0,x^2,-x)','sin(x)+sin(y)-sin(x*y)', 'a*x with a=2', 'a+b with a=x,b=2*x', 'a with a=sqrt(x)', 'f(x)', 'f(x+y)',
  ];
  const points=[[-2.25,.75,1.25],[-.75,-1.25,.5],[-.125,.25,-.75],[0,.5,.75],[.125,.75,1.25],[.75,1.25,-.5],[1.5,-.75,.25],[2.25,2.5,-1.25]];
  const functions={f:{parameters:['t'],body:'sin(t)+t^2'}};
  const loopFunctions={
   g:{parameters:['n','a','b','c','d'],body:'{n=0:0,a^2+b^2>4:n,g(n-1,a^2-b^2+c,2*a*b+d,c,d)}'},
   c:{parameters:['n','v'],body:'{n=0:v,c(n-1,cos(v))}'},
   u:{parameters:['n','v'],body:'{n=0:v,u(n-1,v+1)}'},
   h:{parameters:['n','v'],body:'{n=0:v,ln(v)>0:h(n-1,v-3),h(n-1,v+1)}'},
   r:{parameters:['n','v'],body:'{n=0:v,r(n-1,2.8*v*(1-v))}'},
  };
  const failures=[];let comparisons=0,derivatives=0;
  const evaluate=(source,point,degrees)=>{
   try { const v=engine({operation:'evaluate',source,context:{variables:Object.fromEntries(['x','y','z'].map((k,i)=>[k,{type:'number',value:point[i]}])),angle_mode:degrees?'degrees':'radians',functions:{...functions,...loopFunctions}}});return v.type==='number'?v.value:v.type==='bool'?(v.value?1:0):null; }catch{return null;}
  };
  for(const degrees of [false,true]) for(const source of sources) {
   const program=engine({operation:'compile_shader',source,inputs:['x','y','z'],context:{angle_mode:degrees?'degrees':'radians',functions}});
   const data=gpu(program,points);
   points.forEach((point,i)=>{
    const expected=evaluate(source,point,degrees);const valid=data[5*i+4]===1;
    comparisons++;
    if(valid!==(expected!==null)||valid&&Math.abs(data[5*i]-expected)>2e-4*Math.max(1,Math.abs(expected))||valid&&!Number.isFinite(Number(expected))&&data[5*i]!==Number(expected)) failures.push({source,degrees,point,expected,actual:Array.from(data.slice(5*i,5*i+5))});
    if(!valid||/floor|ceil|round|trunc|sign|%|mod|\{|if\(|min|max|abs/.test(source))return;
    for(let axis=0;axis<3;axis++) {
     const before=[...point],after=[...point];before[axis]-=1e-5;after[axis]+=1e-5;
     const a=evaluate(source,before,degrees),b=evaluate(source,after,degrees);
     if(a===null||b===null||point[axis]===0)continue;
     const reference=(b-a)/2e-5;if(!Number.isFinite(reference))continue;
     derivatives++;
     if(Math.abs(data[5*i+axis+1]-reference)>2e-3*Math.max(1,Math.abs(reference)))failures.push({source,degrees,point,axis,reference,derivative:data[5*i+axis+1]});
    }
   });
  }
  // Loops (tail-recursive functions): the GPU's `for` against the interpreter over a grid.
  // Escape counts are chaotic at the set's edge, where float32 and float64 may part by a pass or
  // two, so those points are counted rather than failed; elsewhere the two must agree.
  const loopReport=[];
  for(const [source,lo,hi,tolerance,edgeShare] of [
   ['g(24,0,0,x,y)',[-2.4,-1.2],[1,1.2],0,0.04],['g(60,0,0,x,y)',[-2.4,-1.2],[1,1.2],0,0.06],
   ['c(40,x)',[-50,0],[50,0],1e-4,0],['u(100,x)',[-50,0],[50,0],1e-3,0],['h(10,x)',[-8,0],[8,0],1e-4,0],['r(30,x/20+0.5)',[-9,0],[9,0],1e-4,0],
  ]) {
   const program=engine({operation:'compile_shader',source,inputs:['x','y','z'],context:{functions:loopFunctions}});
   const n=source.startsWith('g(')?48:200,pts=[];
   for(let i=0;i<n;i++)for(let j=0;j<(hi[1]===0?1:n);j++)pts.push([lo[0]+(hi[0]-lo[0])*i/(n-1),hi[1]===0?0:lo[1]+(hi[1]-lo[1])*j/(n-1),0]);
   const data=gpu(program,pts);let bad=0,first=null;
   pts.forEach((point,i)=>{
    const expected=evaluate(source,point,false),valid=data[5*i+4]===1;
    if(valid!==(expected!==null)||valid&&Math.abs(data[5*i]-expected)>tolerance){bad++;if(bad===1)first={point,expected,actual:Array.from(data.slice(5*i,5*i+5))};}
   });
   loopReport.push({source,points:pts.length,disagree:bad,nodes:program.nodes,first});
   if(bad>edgeShare*pts.length)failures.push({loop:source,disagree:bad,of:pts.length});
  }
  const bounds={x_min:-2,x_max:2,y_min:-2,y_max:2};
  function graph(expression,viewport=bounds,prefer=true) {
   return engine({operation:'graph',expressions:[{id:'g',visible:true,kind:{type:'implicit',expression}}],viewport,options:{samples:600,discontinuity_threshold:8,contour_resolution:32,prefer_implicit_shader:prefer}})[0];
  }
  const renderCanvas=document.createElement('canvas');const shaderErrors=[];
  const renderer=new Renderer2D(renderCanvas,e=>shaderErrors.push(String(e)));
  const transform={cx:0,cy:0,sx:64,sy:64,width:256,height:256,dpr:1};
  async function render(expression) {
   const g=graph(expression);if(!g.implicit_shader)throw Error('Expected compiled graph '+expression);
   renderer.setLayers([{id:'g',kind:'implicit',shader:g.implicit_shader.program,color:[1,0,0],alpha:1,width:2}],{x:0,y:0},64);
   // Poll completion; production receives its redraw callback instead.
   let pixels;
   for(let i=0;i<30;i++) {
    renderer.draw(transform);const context=renderCanvas.getContext('webgl2');pixels=new Uint8Array(256*256*4);context.readPixels(0,0,256,256,context.RGBA,context.UNSIGNED_BYTE,pixels);
    if(shaderErrors.length||pixels.some((x,i)=>i%4===3&&x>0))break;
    await new Promise(resolve=>setTimeout(resolve,20));
   }
   return pixels;
  }
  const circle=await render('x*x+y*y-1');
  let circleMissing=0;for(let y=0;y<256;y++)for(let x=0;x<256;x++)if(Math.abs(Math.hypot(x+.5-128,y+.5-128)-64)<.7&&circle[(y*256+x)*4+3]<100)circleMissing++;
  if(circleMissing>5)failures.push({render:"circle has interior gaps",circleMissing});
  let ink=0,offCurve=0;for(let y=0;y<256;y++)for(let x=0;x<256;x++)if(circle[(y*256+x)*4+3]>100){ink++;if(Math.abs(Math.hypot(x+.5-128,y+.5-128)-64)>3)offCurve++;}
  if(ink<300||offCurve>0)failures.push({render:'circle',ink,offCurve});
  const pole=await render('1/(x*y)');
  if(pole.some((v,i)=>i%4===3&&v>0))failures.push({render:'pole invented roots'});
  const squared=await render('(x*y-0.5)^2');if(!squared.some((v,i)=>i%4===3&&v>0))failures.push({render:'even multiplicity disappeared'});
  const parameterFamilies=[
   a=>`x-(${a})`, a=>`x*x+y*y-(${a}+3)`,
   a=>`sin((${a}+2)*x)+cos(y)-.25`, a=>`(x*y)^(${a})-.5`,
   a=>`x/(y-(${a}))-.25`,
  ];
  let parameterComparisons=0;
  const renderGL=renderCanvas.getContext('webgl2');let parameterCompilations=0;
  const createProgram=renderGL.createProgram.bind(renderGL);
  renderGL.createProgram=()=>{parameterCompilations++;return createProgram();};
  for(const family of parameterFamilies) {
   let previous;
   const before=parameterCompilations;
   for(const a of [-1.5,-1,-.5,0,.5,1,1.5,2]) {
    const expression=family(a),g=graph(expression);
    // A parameter may make the zero set empty; that needs no GPU program.
    if(!g.implicit_shader)continue;
    const program=g.implicit_shader.program;
    if(previous&&(previous.function!==program.function||previous.prelude!==program.prelude)) failures.push({reuse:'value changed shader source',expression});
    previous=program;
    const data=gpu(program,points);
    points.forEach((point,i)=>{
     const expected=evaluate(expression,point,false),valid=data[5*i+4]===1;
     parameterComparisons++;
     if(valid!==(expected!==null)||valid&&Math.abs(data[5*i]-expected)>2e-4*Math.max(1,Math.abs(expected))||valid&&!Number.isFinite(Number(expected))&&data[5*i]!==Number(expected)) failures.push({parameter:expression,point,expected,actual:Array.from(data.slice(5*i,5*i+5))});
    });
    await render(expression);
   }
   if(parameterCompilations-before>1)failures.push({reuse:'compiled on parameter changes',compilations:parameterCompilations-before});
  }
  renderer.dispose();
  const cacheErrors=[];const cache=new ExpressionShaderCache(gl,e=>cacheErrors.push(String(e)),()=>{});
  const invalid={version:1,inputs:1,nodes:1,phases:[],prelude:'invalid GLSL;',function:''};
  for(let i=0;i<30&&!cacheErrors.length;i++){cache.get(invalid);await new Promise(resolve=>setTimeout(resolve,10));}cache.dispose();
  if(cacheErrors.length!==1)failures.push({fallback:'expected one driver failure',errors:cacheErrors});
  const perf=[];for(const span of [10,50,200]) {
   const viewport={x_min:-span,x_max:span,y_min:-span,y_max:span};
   const expression='sin(1.3*x)+cos(.7*y)-sin(x*y+.2*x)';
   const start=performance.now();const g=graph(expression,viewport);const elapsed=performance.now()-start;
   perf.push({span,ms:elapsed,shader:!!g.implicit_shader,previewVertices:g.contours.flat().length});
  }
  const benchmarkCanvas=document.createElement('canvas');let pending=false;
  const benchRenderer=new Renderer2D(benchmarkCanvas,e=>shaderErrors.push(String(e)),()=>{pending=true;});
  const benchGraph=graph('sin(x)+sin(y)-sin(x*y)',{x_min:-10,x_max:10,y_min:-10,y_max:10});
  benchRenderer.setLayers([{id:'g',kind:'implicit',shader:benchGraph.implicit_shader.program,color:[1,0,0],alpha:1,width:2}],{x:0,y:0},51.2);
  const benchTransform={cx:0,cy:0,sx:51.2,sy:38.4,width:1024,height:768,dpr:1};
  for(let i=0;i<1000;i++){pending=false;benchRenderer.draw(benchTransform);if(!pending)break;await new Promise(resolve=>setTimeout(resolve,10));}
  if(pending)throw Error('GPU driver did not finish expression compilation within 10 seconds');
  const benchGL=benchmarkCanvas.getContext('webgl2');const debug=benchGL.getExtension('WEBGL_debug_renderer_info');
  const device=debug?benchGL.getParameter(debug.UNMASKED_RENDERER_WEBGL):benchGL.getParameter(benchGL.RENDERER);
  const frames=[];for(let i=0;i<8;i++){const start=performance.now();benchRenderer.draw(benchTransform);benchGL.readPixels(0,0,1,1,benchGL.RGBA,benchGL.UNSIGNED_BYTE,new Uint8Array(4));if(i>=3)frames.push(performance.now()-start);}
  frames.sort((a,b)=>a-b);const synchronizedDrawMedianMs=frames[Math.floor(frames.length/2)], softwareRendering=benchRenderer.softwareRendering;benchRenderer.dispose();
  const standAlone=JSON.parse(wasm.compile_shader('sin(x*y)+z^2',['x','y','z'],'{}'));
  if(standAlone.inputs!==3)failures.push({wasmExport:'wrong input count'});
  return {loops:loopReport,expressions:sources.length,comparisons,derivatives,parameterComparisons,parameterCompilations,failures:failures.slice(0,25),shaderErrors,perf,render:{device,softwareRendering,width:1024,height:768,synchronizedDrawMedianMs}};
 });
 // Restricted implicit graphs, inequality/region fills and polar implicit fields:
 // the GPU picture against the engine's own CPU geometry for the same source.
 // Every pixel where they disagree must lie within 1px of a CPU edge.
 const restricted=await page.evaluate(async()=>{
  const wasm=await import('/src/wasm/locus_wasm.js');await wasm.default();
  const engine=r=>JSON.parse(wasm.engine(JSON.stringify(r)));
  const {Renderer2D}=await import('/src/graph/renderers/2d.ts');
  const {build2D}=await import('/src/graph/layers.ts');
  const N=256,S=64,bounds={x_min:-2,x_max:2,y_min:-2,y_max:2};
  const transform={cx:0,cy:0,sx:S,sy:S,width:N,height:N,dpr:1};
  const sample=(source,degrees,prefer,c={})=>{
   const out=engine({operation:'graph_source',id:'g',source,viewport:c.viewport||bounds,context:{angle_mode:degrees?'degrees':'radians',...(c.functions?{functions:c.functions}:{})},
    options:{samples:600,discontinuity_threshold:8,contour_resolution:prefer?32:400,prefer_implicit_shader:prefer,...(c.hidden?{hidden_line_ids:['g']}:{})}});
   return Array.isArray(out)?out[0]:(out.graph??out);
  };
  const cases=[
   {name:'restricted circle x>0',source:'x^2+y^2=1 {x>0}',kind:'stroke',required:true},
   {name:'restricted circle band',source:'x^2+y^2=1 {-0.5<y<0.75}',kind:'stroke',required:true},
   {name:'restricted two groups',source:'x^2+y^2=1 {x>0.5}{y>0.5}',kind:'stroke',required:true},
   {name:'restricted wave field',source:'sin(x)+sin(y)=sin(x*y) {x>0 and y<1}',kind:'stroke',required:true},
   {name:'restricted degrees',source:'sin(90x)=cos(90y) {x>0}',kind:'stroke',degrees:true,required:true},
   {name:'polar implicit radians',source:'r^2=2+sin(theta/2)',kind:'stroke',required:false},
   {name:'polar implicit degrees',source:'r^2=2+sin(theta/2)',kind:'stroke',degrees:true,required:false},
   {name:'inequality',source:'y<=x^2',kind:'fill',required:true},
   {name:'inequality restricted',source:'x^2+y^2<=1 {x>0}',kind:'fill',required:true},
   {name:'inequality degrees',source:'y>=sin(90x)',kind:'fill',degrees:true,required:true},
   {name:'region',source:'y>=x^2 and y<=1.5',kind:'fill',required:true},
   // Strict relations draw dashed boundaries, which the GPU stroke pass cannot: CPU only.
   {name:'strict inequality stays on the CPU',source:'y<x^2',kind:'cpu'},
   {name:'strict inequality degrees stays on the CPU',source:'y>sin(90x)',kind:'cpu',degrees:true},
   {name:'strict region stays on the CPU',source:'y>x^2 and y<1.5',kind:'cpu'},
   // A jump field needs a boundary stroke the GPU cannot project: CPU while its lines are shown.
   {name:'jump fill with lines stays on the CPU',source:'floor(x)<=y',kind:'cpu'},
   // With the lines hidden there is no stroke to draw, so the same fills take the GPU.
   {name:'hidden jump fill',source:'floor(x)<=y',kind:'fill',hidden:true,required:true},
   {name:'hidden strict fill',source:'y<x^2',kind:'fill',hidden:true,required:true},
   {name:'hidden strict degrees fill',source:'y>sin(90x)',kind:'fill',hidden:true,degrees:true,required:true},
   {name:'hidden mandelbrot fill',source:'g(24,0,0,x,y)<14',kind:'fill',hidden:true,required:true,loop:true,
    functions:{g:{parameters:['n','a','b','c','d'],body:'{n=0:0,a^2+b^2>4:n,g(n-1,a^2-b^2+c,2*a*b+d,c,d)}'}}},
   {name:'mandelbrot with lines shown stays on the CPU',source:'g(24,0,0,x,y)<14',kind:'cpu',
    functions:{g:{parameters:['n','a','b','c','d'],body:'{n=0:0,a^2+b^2>4:n,g(n-1,a^2-b^2+c,2*a*b+d,c,d)}'}}},
  ];
  const canvas=document.createElement('canvas');const errors=[];let pending=false;
  const renderer=new Renderer2D(canvas,e=>errors.push(String(e)),()=>{pending=true;});
  const style={owner:'g',color:'#cc0000',hidden:false,lineStyle:'solid',lineWidth:2,opacity:1};
  async function gpuPixels(graph,hideLines=false) {
   const result={mode:'2d',seq:1,bounds,rows:new Map([['g',{id:'g',graph,error:null,value:null,missing:[]}]]),
    doc:{expressions:[],shades:[],colors:{},regressions:{},styles:new Map([['g',hideLines?{...style,hideLines:true}:style]])}};
   const layers=build2D(result,[]).layers;
   renderer.setLayers(layers,{x:0,y:0},S);
   let pixels;
   for(let i=0;i<40;i++) {
    pending=false;renderer.draw(transform);const g=canvas.getContext('webgl2');pixels=new Uint8Array(N*N*4);g.readPixels(0,0,N,N,g.RGBA,g.UNSIGNED_BYTE,pixels);
    if(errors.length||!pending)break;
    await new Promise(r=>setTimeout(r,20));
   }
   return pixels;
  }
  // GL rows count from the bottom; graph y grows up, so row index == graph row.
  const px=(x)=>(x+.5-N/2)/S, py=(y)=>(y+.5-N/2)/S;
  function distanceTo(paths,x,y) {
   let best=Infinity;
   for(const path of paths) for(let i=1;i<path.length;i++) {
    const a=path[i-1],b=path[i];const dx=b.x-a.x,dy=b.y-a.y,l=dx*dx+dy*dy;
    let t=l?((x-a.x)*dx+(y-a.y)*dy)/l:0;t=Math.max(0,Math.min(1,t));
    best=Math.min(best,Math.hypot(a.x+t*dx-x,a.y+t*dy-y));
   }
   return best*S; // pixels
  }
  const inTriangle=(t,x,y)=>{
   const s=(a,b)=>(b.x-a.x)*(y-a.y)-(b.y-a.y)*(x-a.x);
   const d1=s(t[0],t[1]),d2=s(t[1],t[2]),d3=s(t[2],t[0]);
   return !((d1<0||d2<0||d3<0)&&(d1>0||d2>0||d3>0));
  };
  const failures=[],report=[];
  for(const c of cases) {
   try {
    const fast=sample(c.source,c.degrees,true,c),cpu=sample(c.source,c.degrees,false,c);
    if(c.kind==='cpu') {
     if(fast.implicit_shader)failures.push({case:c.name,problem:'strict boundary was drawn on the GPU'});
     else if(!(fast.inequality_mesh?.length>0)||!(fast.contours?.length>0||fast.styled_contours?.length>0))failures.push({case:c.name,problem:'CPU geometry missing'});
     else report.push({case:c.name,cpuTriangles:fast.inequality_mesh.length});
     continue;
    }
    if(!fast.implicit_shader) {
     if(c.required) failures.push({case:c.name,problem:'not drawn on the GPU'});
     else report.push({case:c.name,skipped:'engine kept this on the CPU'});
     continue;
    }
    const shaderKind=fast.implicit_shader.kind;
    if(shaderKind!==(c.kind==='fill'?'fill':'expression')){failures.push({case:c.name,problem:'unexpected shader kind '+shaderKind});continue;}
    if(c.kind==='stroke'&&c.name.startsWith('restricted')&&!fast.implicit_shader.mask) failures.push({case:c.name,problem:'restriction not delivered as a mask'});
    const pixels=await gpuPixels(fast,c.kind==='fill');
    if(errors.length){failures.push({case:c.name,shaderErrors:errors.splice(0)});continue;}
    const triangles=cpu.inequality_mesh||[];
    // A fill ends at its boundary strokes and at a restriction's cut, which is
    // an edge of the mesh no other triangle shares.
    const outline=[];
    if(c.kind==='fill') {
     const key=p=>Math.round(p.x*1e7)+','+Math.round(p.y*1e7),uses=new Map();
     for(const t of triangles) for(let i=0;i<3;i++) {
      const a=t[i],b=t[(i+1)%3],k=[key(a),key(b)].sort().join('|');
      const use=uses.get(k);if(use)use.n++;else uses.set(k,{n:1,path:[a,b]});
     }
     for(const use of uses.values()) if(use.n===1)outline.push(use.path);
    }
    const edges=[...cpu.contours,...(cpu.styled_contours||[]).map(s=>s.points),...outline];
    let disagree=0,far=0,ink=0,covered=0,total=0;
    for(let y=2;y<N-2;y++) for(let x=2;x<N-2;x++) {
     const gx=px(x),gy=py(y),a=pixels[(y*N+x)*4+3];
     let gpuOn,cpuOn,reach;
     if(c.kind==='fill') {
      // The fill alone (default opacity .22) is dimmer than a stroke.
      gpuOn=a>=0.11*255;cpuOn=triangles.some(t=>inTriangle(t,gx,gy));reach=1.5;
     } else {
      gpuOn=a>=0.5*255;cpuOn=distanceTo(edges,gx,gy)<=1.0;reach=2.5;
     }
     if(gpuOn)ink++;
     if(gpuOn===cpuOn)continue;
     disagree++;
     if(distanceTo(edges,gx,gy)>reach)far++;
    }
    if(c.kind==='stroke') {
     // The restriction must not delete the whole curve either.
     for(const path of cpu.contours) for(const p of path) {
      const x=Math.round(p.x*S+N/2-.5),y=Math.round(p.y*S+N/2-.5);
      if(x<3||y<3||x>=N-3||y>=N-3)continue;
      total++;
      let on=false;for(let dy=-2;dy<=2&&!on;dy++)for(let dx=-2;dx<=2&&!on;dx++)on=pixels[((y+dy)*N+x+dx)*4+3]>=128;
      if(on)covered++;
     }
     if(total&&covered/total<.97)failures.push({case:c.name,problem:'GPU curve misses CPU contour',covered,total});
    }
    if(c.kind==='fill'&&!c.hidden) {
     // With the boundary strokes on, solid stroke pixels (opaque, unlike the
     // fill) must sit on a CPU boundary: a restriction must clip them too.
     const lined=await gpuPixels(fast,false);
     if(errors.length){failures.push({case:c.name,shaderErrors:errors.splice(0)});continue;}
     const boundaries=[...cpu.contours,...(cpu.styled_contours||[]).map(s=>s.points)];
     let strokeInk=0,strokeStray=0;
     for(let y=2;y<N-2;y++) for(let x=2;x<N-2;x++) if(lined[(y*N+x)*4+3]>=0.9*255) {
      strokeInk++;
      if(distanceTo(boundaries,px(x),py(y))>2.5)strokeStray++;
     }
     if(!strokeInk)failures.push({case:c.name,problem:'no boundary stroke drawn'});
     if(strokeStray)failures.push({case:c.name,problem:'boundary stroke away from any CPU boundary',strokeStray,strokeInk});
    }
    if(far>0)failures.push({case:c.name,problem:'pixels disagree away from any CPU edge',far,disagree});
    if(!ink)failures.push({case:c.name,problem:'nothing drawn'});
    report.push({case:c.name,ink,disagree,far});
   } catch(e) {failures.push({case:c.name,error:String(e&&e.message||e)});}
  }
  renderer.dispose();
  return {failures,report};
 });
 console.log(JSON.stringify(restricted,null,2));
 await page.evaluate(async()=>{
  const loaded=name=>performance.getEntriesByType('resource').map(e=>e.name).find(url=>new URL(url).pathname===name)||name;
  const {useGraph}=await import(loaded('/src/state/store.ts'));
  const {expression}=await import('/src/state/model.ts');
  const {useScene}=await import(loaded('/src/engine/scene.ts'));
  window.__shaderCheckScene=useScene;
  useGraph.setState({mode:'2d',view:{xMin:-10,xMax:10,yMin:-7,yMax:7},rows:[expression('\\sin(x)+\\sin(y)=\\sin(x y)','oxblood')]});
 });
 await page.waitForFunction(softwareRendering => {
  const s=window.__shaderCheckScene.getState();
  const row=s.result && [...s.result.rows.values()].find(r=>r.graph);
  return !s.busy && row && Boolean(row.graph.implicit_shader) === !softwareRendering;
 },result.render.softwareRendering,{timeout:10000});
 if (result.render.softwareRendering) {
  // The app deliberately uses worker geometry on software WebGL. Exercise
  // the shader-backed SVG export too, using a real engine-generated shader scene.
  const injected=await page.evaluate(async()=>{
   const wasm=await import('/src/wasm/locus_wasm.js');await wasm.default();
   const scene=window.__shaderCheckScene;
   const current=scene.getState().result;
   const {rows}=JSON.parse(wasm.engine(JSON.stringify({operation:'scene',latex:true,viewport:current.bounds,
    document:{expressions:current.doc.expressions},options:{prefer_implicit_shader:true}})));
   if (!rows.some(row=>row.graph?.implicit_shader)) return false;
   scene.setState({result:{...current,rows:new Map(rows.map(row=>[row.id,row]))}});
   return true;
  });
  assert.equal(injected,true);
 }
 await page.screenshot({path:'/tmp/locus-expression-shader.png'});
 await page.getByRole('button',{name:'Export',exact:true}).click();
 const [download]=await Promise.all([page.waitForEvent('download'),page.getByRole('menuitem',{name:'Export SVG',exact:true}).click()]);
 const svg=await readFile(await download.path(),'utf8');
 assert.match(svg,/<image[^>]+href="data:image\/png;base64,/);
 assert.ok(!svg.includes('[object Object]'));
 console.log(JSON.stringify(result,null,2));
 assert.deepEqual(result.failures,[]);assert.deepEqual(result.shaderErrors,[]);
 assert.deepEqual(restricted.failures,[]);
 assert.ok(result.perf.every(p=>p.shader));
} finally {await browser.close();}
