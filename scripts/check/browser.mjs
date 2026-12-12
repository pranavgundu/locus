import { spawn } from 'node:child_process';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5197';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, [
  'node_modules/vite/bin/vite.js', '--port', '5197', '--strictPort', '--host', '127.0.0.1',
], { stdio: ['ignore', 'pipe', 'pipe'] });
let serverOutput = '';
server?.stdout.on('data', data => { serverOutput = (serverOutput + data).slice(-4000); });
server?.stderr.on('data', data => { serverOutput = (serverOutput + data).slice(-4000); });
const run = script => new Promise((resolve, reject) => {
  console.log(`\nRunning ${script}`);
  const child = spawn(process.execPath, [`scripts/check/${script}`], { stdio: 'inherit', env: { ...process.env, LOCUS_URL: url } });
  child.on('error', reject);
  child.on('exit', (code, signal) => code === 0 ? resolve() : reject(new Error(`${script} failed (${signal || code})`)));
});
try {
  for (let attempt = 0; ; attempt++) {
    try { if ((await fetch(url, { signal: AbortSignal.timeout(1000) })).ok) break; } catch {}
    if (server?.exitCode != null || attempt >= 90) throw new Error(`Test server did not become ready.\n${serverOutput}`);
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  // LOCUS_SKIP_CHECKS: comma-separated scripts to leave out (see .github/workflows/ci.yml).
  const skip = new Set((process.env.LOCUS_SKIP_CHECKS || '').split(',').filter(Boolean));
  for (const script of ['autosave-recovery.mjs', 'app-interactions.mjs', 'mobile-ui.mjs', 'key-points.mjs', 'matrix-grid.mjs', 'graph-ui.mjs', 'expression-shaders.mjs', 'shortcuts.mjs', 'log-axes.mjs', 'version-history.mjs']) {
    if (skip.has(script)) console.log(`\nSkipping ${script}`);
    else await run(script);
  }
  console.log('\nAll browser, mobile, interaction, matrix, GPU, shortcut, log-axis and version history checks passed.');
} finally { server?.kill(); }
