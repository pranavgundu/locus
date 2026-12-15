// Opt-in live numerical comparison against the public Desmos calculator.
// Requires network + Playwright Chromium + a freshly built `bun run wasm`.
// Does not upload user documents: only the synthetic examples below.
import { chromium } from 'playwright';
import { readFile, writeFile } from 'node:fs/promises';
import init, { engine } from '../../src/wasm/locus_wasm.js';
await init({ module_or_path: await readFile(new URL('../../src/wasm/locus_wasm_bg.wasm', import.meta.url)) });
const sources = [
  'mean([1,5,5,10])', 'median([1,5,5,10])', 'min([1,5,5,10])', 'max([1,5,5,10])',
  ...Array.from({length:5},(_,q)=>`quartile([1,5,5,10],${q})`),
  ...[0,0.1,0.25,0.5,0.75,0.9,1].map(q=>`quantile([1,5,5,10],${q})`),
  'stdev([1,2,3])','stdevp([1,2,3])','var([1,2,3])','mad([1,5,5,10])',
  'cov([1,2,3],[2,4,6])','covp([1,2,3],[2,4,6])','corr([1,2,3],[6,4,2])','spearman([1,2,3],[6,4,2])',
  'count([1,5,5,10])','total([1,5,5,10])','gcd(6,12,18)','lcm(2,3,4)','mod(-1,5)','round(1.3254,2)','nPr(6,2)','nCr(6,2)',
  'normaldist().pdf(0)','normaldist().cdf(-1,1)','normaldist().inversecdf(0.975)',
  'tdist(10).cdf(0)','tdist(10).inversecdf(0.975)','chisqdist(2).cdf(2)',
  'binomialdist(4,0.5).pdf(2)','binomialdist(4,0.5).cdf(1,2)','binomialdist(4,0.5).cdf(2,2)',
  'poissondist(2).pdf(0)','geodist(0.5).pdf(1)','geodist(0.5).cdf(2)',
  'binomialdist(4,0.5).pdf(1.6)','poissondist(2).pdf(2.2)','geodist(0.5).pdf(1.2)',
  'discretedist([0.5,1.5]).pdf(0.5)','discretedist([0.5,1.5]).pdf(1)',
  'discretedist([1,2,3],[1,2,1]).cdf(1,2)',
  ...['ttest([1,2,3])','ttest(3,2,1)','ztest([1,2,3],0.5)','ztest(3,2,0.5)',
    'ttest([1,2,3],[4,5,6])','ttest(3,2,1,3,5,1)',
    'ztest([1,2,3],1,[4,5,6],2)','ztest(3,2,1,3,5,2)','zproptest(45,80)','zproptest(40,80,40,80)']
    .flatMap(s=>['estimate','stderr','p','score','conf(0.95).lower','conf(0.95).upper'].map(p=>`${s}.${p}`)),
  'chisqgof([30,20,25,25]).score','chisqgof([30,20,25,25]).dof','chisqtest([2,8],[4,6]).p',
  ...['normaldist(3,2)','uniformdist(0,4)','tdist(10,6,2)','chisqdist(10)',
    'binomialdist(10,0.3)','poissondist(5)','geodist(0.7)','discretedist([0.5,1.5],[1,3])']
    .flatMap(s=>['mean','median','var','stdev'].map(p=>`${s}.${p}`)),
  'ttest([1,2,3]).null(2).p','ttest([1,2,3]).pleft','ttest([1,2,3]).pright',
  'zproptest(45,80).null(0.6).p','zproptest(45,80,40,80).null(0.1).p',
  ...Array.from({length:20},(_,i)=>i+1).flatMap(k=>[
    `mean([1...${k}])`,`total([1...${k}])`,`normaldist(${k},2).cdf(${k})`,`uniformdist(0,${k}).inversecdf(0.25)`]),
];
const latex = source => source.replace(/\b([a-zA-Z][a-zA-Z0-9]*)(?=\()/g, (_, n) => `\\operatorname{${n}}`)
  .replace(/\.([a-z]+)(?![a-z(])/g, (_, n)=>n.length === 1 ? `.${n}` : `.\\operatorname{${n}}`);
const browser = await chromium.launch({ headless:true });
let failures = [];
try {
  const page = await browser.newPage();
  await page.goto('https://www.desmos.com/calculator', {waitUntil:'networkidle',timeout:60000});
  // One calculator per batch avoids state/definition contamination.
  for (let start=0; start<sources.length; start+=40) {
    const batch=sources.slice(start,start+40);
    await page.evaluate(expressions=>{ Calc.setBlank(); Calc.setExpressions(expressions); }, batch.map((s,i)=>({id:`case${i}`,latex:latex(s)})));
    await page.waitForFunction(n=>Array.from({length:n},(_,i)=>`case${i}`).every(id=>Calc.expressionAnalysis[id]),batch.length);
    const reference=await page.evaluate(()=>Calc.expressionAnalysis);
    batch.forEach((source,i)=>{
      const r=reference[`case${i}`]; let actual;
      try { actual=JSON.parse(engine(JSON.stringify({operation:'evaluate',source}))); }
      catch (error) { actual={error:String(error)}; }
      const expected=r?.evaluation?.value;
      if (typeof expected!=='number' || !Number.isFinite(expected) || actual.type!=='number' || Math.abs(actual.value-expected)>1e-7*Math.max(1,Math.abs(expected))) {
        failures.push({source,latex:latex(source),desmos:r,locus:actual});
      }
    });
  }
  const report={checked:sources.length,passed:sources.length-failures.length,failures};
  const reportPath=process.env.AUDIT_REPORT || '/tmp/locus-desmos-parity.json';
  await writeFile(reportPath,JSON.stringify(report,null,2));
  console.log(JSON.stringify(report,null,2));
  console.log(`Report: ${reportPath}`);
  if(failures.length)process.exitCode=1;
} finally { await browser.close(); }
