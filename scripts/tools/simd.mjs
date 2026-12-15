// Builds the engine with WebAssembly SIMD (simd128) into src/wasm-simd.
// Same crate and glue as `bun run wasm`; only the .wasm differs (the loader swaps the bytes).
// Separate target dir so the plain and SIMD builds never invalidate each other.
import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const root = new URL('../../', import.meta.url).pathname;
const out = join(root, 'src/wasm-simd');
const run = (cmd, args, env = {}) => {
  const r = spawnSync(cmd, args, { cwd: root, stdio: 'inherit', env: { ...process.env, ...env } });
  if (r.status !== 0) process.exit(r.status ?? 1);
};

run('wasm-pack', ['build', 'crates/wasm', '--target', 'web', '--out-dir', '../../src/wasm-simd', '--release', '--no-pack', '--no-opt'], {
  RUSTFLAGS: `${process.env.RUSTFLAGS ?? ''} -C target-feature=+simd128`.trim(),
  CARGO_TARGET_DIR: join(root, 'target/wasm-simd'),
});

function findWasmOpt() {
  if (spawnSync('wasm-opt', ['--version']).status === 0) return 'wasm-opt';
  const cache = [join(homedir(), 'Library/Caches/.wasm-pack'), join(homedir(), '.cache/.wasm-pack')];
  for (const dir of cache) {
    if (!existsSync(dir)) continue;
    for (const d of readdirSync(dir)) {
      const bin = join(dir, d, 'bin/wasm-opt');
      if (existsSync(bin)) return bin;
    }
  }
  return null;
}

const wasm = join(out, 'locus_wasm_bg.wasm');
const opt = findWasmOpt();
if (!opt) {
  console.warn('wasm-opt not found; leaving the SIMD build unoptimised');
} else {
  run(opt, [wasm, '-o', wasm, '-O3', '--enable-simd', '--enable-bulk-memory', '--enable-nontrapping-float-to-int',
    '--enable-sign-ext', '--enable-mutable-globals', '--enable-reference-types', '--enable-multivalue']);
}
