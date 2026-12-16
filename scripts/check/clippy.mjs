// `node scripts/check/clippy.mjs [--print]`: runs clippy over the workspace (except the desktop
// host, which needs system GTK libraries) and fails only if the warning count grew past the
// baseline in scripts/check/clippy.json. Lower the baseline whenever warnings are fixed.
// Errors (a lint set to deny, or code that does not compile) always fail.
import { spawnSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';

const baseline = JSON.parse(await readFile(new URL('./clippy.json', import.meta.url), 'utf8')).warnings;
const run = spawnSync('cargo', ['clippy', '--workspace', '--exclude', 'locus', '--all-targets', '--locked', '--message-format=json'],
  { encoding: 'utf8', maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'inherit'] });
const seen = new Map(); // dedupe: a lint in a lib is reported once per target that compiles it
let errors = 0;
for (const line of run.stdout.split('\n')) {
  let message;
  try { message = JSON.parse(line); } catch { continue; }
  if (message.reason !== 'compiler-message' || !message.message.code) continue;
  const { level, code, spans, rendered } = message.message;
  const span = spans.find(s => s.is_primary) || spans[0];
  if (level === 'error') { errors++; process.stderr.write(rendered); }
  if (level !== 'warning' || !code.code.startsWith('clippy::')) continue;
  seen.set(`${code.code}@${span?.file_name}:${span?.line_start}:${span?.column_start}`, code.code);
}
const byLint = {};
for (const lint of seen.values()) byLint[lint] = (byLint[lint] || 0) + 1;
if (process.argv.includes('--print')) console.log(Object.entries(byLint).sort((a, b) => b[1] - a[1]).map(([k, v]) => `${String(v).padStart(4)} ${k}`).join('\n'));
console.log(`clippy warnings: ${seen.size} (baseline ${baseline}), errors: ${errors}`);
if (run.status !== 0 && !errors) { console.error('cargo clippy failed without a diagnostic'); process.exit(1); }
if (errors || seen.size > baseline) process.exit(1);
