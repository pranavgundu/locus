// Times the block interpreter in the plain and SIMD builds: ns per lane and ratio.
// Needs `bun run wasm` and `bun run wasm:simd` first. Run on an otherwise idle machine.
import { readFile } from 'node:fs/promises';
import os from 'node:os';

async function load(dir) {
  const m = await import(`../../src/${dir}/locus_wasm.js`);
  await m.default({ module_or_path: await readFile(new URL(`../../src/${dir}/locus_wasm_bg.wasm`, import.meta.url)) });
  return m;
}
const plain = await load('wasm');
const simd = await load('wasm-simd');

const programs = [
  ['a*x+b (arith)', '2.5*x-1.25', true],
  ['sqrt(x*x+1)/(x+0.5) (arith)', 'sqrt(x*x+1)/(x+0.5)', true],
  ['piecewise compare/select', 'if(x<-1,x*x,if(x<1,2*x+1,x*0.5-3))', true],
  ['min/max/abs', 'max(abs(x),min(x,1))', true],
  ['sin(x)*x (transcendental)', 'sin(x)*x', false],
  ['exp(-x*x) (transcendental)', 'exp(-x*x)', false],
];
const lanes = 4096;
const blocks = 200;
const median = (a) => [...a].sort((x, y) => x - y)[a.length >> 1];
const time = (m, src) => {
  for (let i = 0; i < 5; i++) m.bench_block(src, lanes, blocks);
  const t = [];
  for (let i = 0; i < 30; i++) {
    const s = performance.now();
    m.bench_block(src, lanes, blocks);
    t.push(performance.now() - s);
  }
  return (median(t) * 1e6) / (lanes * blocks);
};
console.log(`load average ${os.loadavg().map((v) => v.toFixed(2)).join(' ')}, ${os.cpus()[0].model}`);
console.log('program'.padEnd(34), 'plain ns/lane', 'simd ns/lane', 'ratio');
for (const [name, src, arith] of programs) {
  if (plain.bench_block(src, 8, 1) !== simd.bench_block(src, 8, 1)) throw new Error(`${name}: checksums differ`);
  const p = time(plain, src);
  const s = time(simd, src);
  console.log(name.padEnd(34), p.toFixed(2).padStart(13), s.toFixed(2).padStart(12), (p / s).toFixed(2) + 'x', arith ? '' : '(must not regress)');
}
