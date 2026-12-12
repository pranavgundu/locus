// Evaluates a fixed corpus of expressions through the plain and SIMD engine builds and
// requires identical f64 bit patterns (every NaN counts as "undefined").
// Needs `bun run wasm` and `bun run wasm:simd` first.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

async function load(dir) {
  const m = await import(`../../src/${dir}/locus_wasm.js`);
  await m.default({ module_or_path: await readFile(new URL(`../../src/${dir}/locus_wasm_bg.wasm`, import.meta.url)) });
  return m;
}
const plain = await load('wasm');
const simd = await load('wasm-simd');

const corpus = [
  'x', '-x', 'x+1', 'a*x+b', '2*x-3', 'x*x*x', 'abs(x)', 'sqrt(x)', 'sqrt(x*x+1)/(x+0.5)', '1/x', 'x/(x-1)',
  'floor(x)', 'ceil(x)', 'trunc(x)', 'round(x)', 'x mod 3', 'sin(x)*x', 'exp(-x*x)', 'ln(x)', 'x^2.5', 'x^3',
  'min(x,1)', 'max(x,-x)', 'min(0,x)', 'max(x,0)', 'min(x,2,-1)', 'max(abs(x),1)',
  'if(x<0,-x,x)', 'if(x<1,x*x,if(x>=1,2-x,0))', 'if(x>0,sqrt(x),0)', 'if(x==0,1,x)', 'if(x!=0,1/x,0)', 'if(x<=1,x,0)',
  'if(x<1,if(x<0,-1,1),3)', 'if(x>-1 and x<1,x,0)', 'if(x<0 or x>2,x,-x)', 'if(x>0,if(x<1,x,0),1/x)',
  'sqrt(x)+sqrt(-x)', '(x+1)/(x-1)*(x-2)', 'abs(x)-abs(x-1)', 'x*0', '-x*0', 'x+0', 'x-x',
].map((s) => s.replace(/^a\*x\+b$/, '2.5*x-1.25'));

const grid = [];
const specials = [0, -0, 1, -1, 0.5, -0.5, 2, 3, 1e-310, -1e-310, 5e-324, 1e308, -1e308, Infinity, -Infinity, NaN];
grid.push(...specials);
for (let i = 0; i < 1000; i++) grid.push(-12 + (24 * i) / 999);
let seed = 12345;
for (let i = 0; i < 500; i++) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  grid.push((seed / 2 ** 32 - 0.5) * 10 ** ((seed % 7) - 2));
}
// Odd and even lengths, shorter than a block and spanning blocks.
const lengths = [1, 2, 3, 7, 16, 255, 256, 257, grid.length];

const key = (v) => (Number.isNaN(v) ? 'nan' : Object.is(v, -0) ? '-0' : String(v));
let compared = 0;
let skipped = 0;
for (const src of corpus) {
  for (const n of lengths) {
    const xs = Float64Array.from(grid.slice(0, n));
    let a, b;
    try {
      a = plain.eval_block_bits(src, xs);
    } catch {
      skipped++;
      continue;
    }
    b = simd.eval_block_bits(src, xs);
    assert.equal(a.length, b.length, src);
    for (let i = 0; i < a.length; i++) {
      assert.equal(key(a[i]), key(b[i]), `${src} at x=${xs[i]} (n=${n}): plain ${a[i]} vs simd ${b[i]}`);
      compared++;
    }
  }
}
assert.ok(compared > 10000, `corpus barely ran (${compared} lanes)`);
console.log(`simd parity: ${compared} lanes identical across ${corpus.length} programs (${skipped} program/length pairs had no fast program)`);
