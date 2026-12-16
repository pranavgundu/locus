// Bundle size budget: `node scripts/check/size.mjs [dist] [--print]` (after `bun run build`).
// Compares dist/assets with scripts/check/size.json and exits 1 when a file or a total is more than
// its margin over the committed baseline, when a budgeted file is missing (renamed chunk: update
// the budget) or when the number of files matching an entry changed. --print shows the current
// numbers in the budget's format for updating it. Sizes are of the files on disk (gzip -9 for gzip).
import { readdir, readFile } from 'node:fs/promises';
import { gzipSync } from 'node:zlib';
import { join, resolve } from 'node:path';

const args = process.argv.slice(2);
const dist = resolve(args.find(a => !a.startsWith('--')) || 'dist');
const budget = JSON.parse(await readFile(new URL('./size.json', import.meta.url), 'utf8'));
const directory = join(dist, 'assets');
const files = await Promise.all((await readdir(directory)).map(async name => {
  const data = await readFile(join(directory, name));
  return { name, bytes: data.length, gzip: /\.(js|css|wasm)$/.test(name) ? gzipSync(data, { level: 9 }).length : 0 };
}));
const kb = n => (n / 1024).toFixed(1) + ' KiB';
const failures = [];
if (args.includes('--print')) {
  for (const f of files.sort((a, b) => b.bytes - a.bytes)) console.log(`${String(f.bytes).padStart(9)} ${String(f.gzip).padStart(9)} ${f.name}`);
}
for (const entry of budget.files) {
  const found = files.filter(f => new RegExp(entry.match).test(f.name));
  if (found.length !== entry.count) { failures.push(`${entry.name}: expected ${entry.count} file(s) matching /${entry.match}/, found ${found.length}`); continue; }
  for (const f of found) {
    const limit = Math.round(entry.bytes * (1 + entry.margin)), gzipLimit = Math.round(entry.gzip * (1 + entry.margin));
    const status = f.bytes > limit || f.gzip > gzipLimit ? 'FAIL' : 'ok';
    console.log(`${status.padEnd(4)} ${entry.name}: ${kb(f.bytes)} (gzip ${kb(f.gzip)}), budget ${kb(entry.bytes)} +${entry.margin * 100}% = ${kb(limit)}`);
    if (status === 'FAIL') failures.push(`${entry.name} (${f.name}) is ${f.bytes} bytes (gzip ${f.gzip}); limit ${limit} (gzip ${gzipLimit})`);
  }
}
for (const entry of budget.totals) {
  const total = files.filter(f => new RegExp(entry.match).test(f.name)).reduce((s, f) => s + f.bytes, 0);
  const limit = Math.round(entry.bytes * (1 + entry.margin));
  console.log(`${total > limit ? 'FAIL' : 'ok  '} ${entry.name}: ${kb(total)}, budget ${kb(entry.bytes)} +${entry.margin * 100}% = ${kb(limit)}`);
  if (total > limit) failures.push(`${entry.name} total is ${total} bytes; limit ${limit}`);
}
if (failures.length) { console.error('\nSize budget exceeded:\n- ' + failures.join('\n- ')); process.exit(1); }
console.log('\nAll sizes within budget.');
