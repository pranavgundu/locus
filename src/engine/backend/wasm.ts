import wasmUrl from "../../wasm/locus_wasm_bg.wasm?url";

// The SIMD build (`bun run wasm:simd`) is optional: when it is absent the glob is empty.
// Vite rewrites the glob call; runtimes without it (bun test) throw, and the plain
// build is used.
let simdBuilds: Record<string, string> = {};
try {
  simdBuilds = import.meta.glob("../../wasm-simd/locus_wasm_bg.wasm", {
    query: "?url",
    import: "default",
    eager: true,
  }) as Record<string, string>;
} catch {
  /* plain build only */
}
const simdUrl: string | undefined = Object.values(simdBuilds)[0];

// The standard minimal module using a v128 constant and an f64x2 op.
const SIMD_PROBE = new Uint8Array([
  0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1,
  8, 0, 65, 0, 253, 15, 253, 98, 11,
]);

/** Whether this runtime (browser, worker or Tauri webview) validates SIMD modules. */
export const simdSupported: boolean = (() => {
  try {
    return WebAssembly.validate(SIMD_PROBE);
  } catch {
    return false;
  }
})();

/**
 * Which build to prefer. `VITE_LOCUS_WASM=simd|plain` overrides the default, which
 * is `DEFAULT_PREFERS_SIMD`.
 */
const DEFAULT_PREFERS_SIMD = false;
let override: string | undefined;
try {
  override = import.meta.env.VITE_LOCUS_WASM as string | undefined;
} catch {
  /* no Vite env */
}
const wantsSimd = override ? override === "simd" : DEFAULT_PREFERS_SIMD;

/** Module URLs in order of preference; the plain build is always the last resort. */
export function wasmCandidates(): string[] {
  return wantsSimd && simdSupported && simdUrl ? [simdUrl, wasmUrl] : [wasmUrl];
}

async function compileUrl(url: string): Promise<WebAssembly.Module> {
  const response = await fetch(url);
  if (!response.ok)
    throw new Error(`Unable to load calculation engine: ${response.status}`);
  try {
    return await WebAssembly.compileStreaming(response.clone());
  } catch {
    return WebAssembly.compile(await response.arrayBuffer());
  }
}

/** Compile the preferred build, falling back to the next one if it fails. */
export async function compileEngine(): Promise<WebAssembly.Module> {
  const urls = wasmCandidates();
  for (let i = 0; i < urls.length; i++) {
    try {
      return await compileUrl(urls[i]);
    } catch (error) {
      if (i === urls.length - 1) throw error;
    }
  }
  throw new Error("Unable to load calculation engine");
}

let wasm: Promise<typeof import("../../wasm/locus_wasm.js")> | null = null;

export function loadWasm() {
  wasm ??= import("../../wasm/locus_wasm.js").then(async (m) => {
    await m.default({ module_or_path: await compiledModule() });
    return m;
  }).catch((error) => {
    wasm = null;
    throw error;
  });
  return wasm;
}

let compiled: Promise<WebAssembly.Module> | null = null;
export function compiledModule() {
  compiled ??= compileEngine().catch((error) => {
    compiled = null;
    throw error;
  });
  return compiled;
}
