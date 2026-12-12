import { EnginePool } from "./pool";
import { workerLimit } from "./scheduling";
import { compiledModule } from "./wasm";

export const cores =
  typeof navigator === "undefined" ? 1 : navigator.hardwareConcurrency || 1;
const memory =
  typeof navigator === "undefined"
    ? undefined
    : (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
export const pool = new EnginePool(
  workerLimit(cores, memory),
  () => new Worker(new URL("./worker.ts", import.meta.url), { type: "module" }),
  compiledModule,
);

if (import.meta.hot) import.meta.hot.dispose(() => pool.dispose());
