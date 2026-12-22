import { spawn } from 'node:child_process';

// Build generated code first so a green run cannot silently exercise stale WASM.
const commands = [
  ['bun', ['run', 'wasm']],
  ['bun', ['run', 'wasm:mathfield']],
  ['cargo', ['test', '--workspace', '--exclude', 'locus']],
  ['bun', ['run', 'test']],
  ['bun', ['run', 'test:backend:wasm']],
  ['bun', ['run', 'test:runtime:wasm']],
  ['bun', ['run', 'test:editor:wasm']],
  ['bun', ['run', 'test:mathfield']],
  ['bun', ['run', 'test:typesetting']],
  ['bun', ['run', 'test:ui']],
  ['bun', ['run', 'test:share']],
  ['bun', ['run', 'test:resilience']],
  ['bun', ['run', 'test:csp']],
  ['bun', ['run', 'test:embed']],
  ['bun', ['run', 'build']],
];
for (const [command, args] of commands) {
  console.log(`\n=== ${[command, ...args].join(' ')} ===`);
  await new Promise((resolve, reject) => {
    const child = spawn(command, args, { stdio: 'inherit' });
    child.on('error', reject);
    child.on('exit', (code, signal) => code === 0 ? resolve() : reject(new Error(`${command} ${args.join(' ')} failed (${signal || code})`)));
  });
}
console.log('\nAll application checks passed.');
