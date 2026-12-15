import init, { engine } from "../../src/wasm/locus_wasm.js";

await init({ module_or_path: await Bun.file(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });

export const call = (request: unknown) => JSON.parse(engine(JSON.stringify(request)));

export function checked(request: unknown) {
  const result = call(request);
  if (result.error) throw new Error(result.error);
  return result;
}
