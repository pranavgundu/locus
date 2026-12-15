import { expect, test } from "bun:test";
import { EnginePool } from "../../src/engine/backend/pool";
import { sceneConcurrency, workerLimit } from "../../src/engine/backend/scheduling";
test("CPU pool size scales to hardware and reserves UI capacity",()=>{
 expect(workerLimit(8,16)).toBe(7);
 expect(workerLimit(32,16)).toBe(31);
 expect(workerLimit(32,2)).toBe(4);
 expect(workerLimit(1,16)).toBe(1);
 expect(workerLimit(NaN)).toBe(1);
 expect(sceneConcurrency(["function"],7)).toBe(1);
 expect(sceneConcurrency(Array(8).fill("implicit"),7)).toBe(7);
});
class FakeWorker {
 onmessage: ((e: MessageEvent)=>void)|null=null;
 onerror: ((e: ErrorEvent)=>void)|null=null;
 onmessageerror: (()=>void)|null=null;
 messages: any[]=[];
 terminated=false;
 postMessage(message: any){this.messages.push(message);if(message.action!=="init")queueMicrotask(()=>this.onmessage?.({data:{id:message.id,result:message.action}} as MessageEvent));}
 terminate(){this.terminated=true;}
}
test("workers share compiled code and retain installed plans across camera updates",async()=>{
 const workers: FakeWorker[]=[];let compiles=0;
 const modulePromise=Promise.resolve({} as WebAssembly.Module);
 const pool=new EnginePool(3,()=>{const w=new FakeWorker();workers.push(w);return w as unknown as Worker;},()=>{compiles++;return modulePromise;});
 await Promise.all([pool.run({action:"sample",key:"a",prepared:{rows:[]},ids:["g"],viewport:{}},2),pool.run({action:"sample",key:"a",prepared:{rows:[]},ids:["h"],viewport:{}},2)]);
 expect(workers.length).toBe(2);
 expect(compiles).toBe(2); // both receive the same resolved WebAssembly.Module
 expect(workers[0].messages[0].module).toBe(workers[1].messages[0].module);
 await pool.run({action:"sample",key:"a",prepared:{rows:[]},ids:["g"],viewport:{x_min:1}});
 const last=workers[0].messages.at(-1);
 expect(last.prepared).toBeUndefined();
 await pool.run({action:"sample",key:"b",prepared:{rows:["new"]},ids:["g"],viewport:{}});
 expect(workers[0].messages.at(-1).prepared).toEqual({rows:["new"]});
 pool.dispose();expect(workers.every(w=>w.terminated)).toBe(true);
});
test("worker startup failures reject pending work and allow a clean retry",async()=>{
 let attempts=0;
 const pool=new EnginePool(1,()=>new FakeWorker() as unknown as Worker,()=>++attempts===1?Promise.reject(new Error("compile failed")):Promise.resolve({} as WebAssembly.Module));
 await expect(pool.run({action:"execute",request:{operation:"evaluate"}})).rejects.toThrow("compile failed");
 expect(await pool.run({action:"execute",request:{operation:"evaluate"}})).toBe("execute");
 pool.dispose();
});

test("cancelling a generation removes queued work and never lets stale WASM block a newer request", async () => {
  class BusyWorker extends FakeWorker {
    postMessage(message: any) { this.messages.push(message); }
  }
  const workers: FakeWorker[] = [];
  const pool = new EnginePool(2, () => {
    const w = workers.length < 2 ? new BusyWorker() : new FakeWorker();
    workers.push(w); return w as unknown as Worker;
  }, () => Promise.resolve({} as WebAssembly.Module));
  const controller = new AbortController();
  const old = Promise.allSettled(Array.from({ length: 3 }, () =>
    pool.run({ action: "execute", request: { operation: "scene" } }, 2, controller.signal)));
  await Promise.resolve(); await Promise.resolve();
  controller.abort();
  expect(await pool.run({ action: "execute", request: { operation: "evaluate" } })).toBe("execute");
  const results = await old;
  expect(results.every(result => result.status === "rejected" && result.reason.name === "AbortError")).toBe(true);
  // No startup cost was measured, so the newer request replaces one stale worker
  // at once; the other keeps finishing its obsolete job since nothing waits on it.
  expect(workers.slice(0, 2).filter(worker => worker.terminated)).toHaveLength(1);
  expect(workers.slice(0, 2).flatMap(w => w.messages).filter(m => m.action === "execute")).toHaveLength(2);
  // A delayed failure from a terminated generation cannot poison the replacement.
  workers[0].onerror?.({ message: "obsolete failure" } as ErrorEvent);
  expect(await pool.run({ action: "execute", request: { operation: "evaluate" } })).toBe("execute");
  pool.dispose();
});

test("a request cancelled before submission creates no worker", async () => {
  const pool = new EnginePool(2, () => { throw new Error("must not start"); }, () => Promise.resolve({} as WebAssembly.Module));
  const controller = new AbortController(); controller.abort();
  await expect(pool.run({ action: "execute", request: { operation: "scene" } }, 2, controller.signal)).rejects.toMatchObject({ name: "AbortError" });
  expect(pool.size).toBe(0);
});

test("disposed pools reject new work and do not dispatch queued work while shutting down", async () => {
  class BusyWorker extends FakeWorker { postMessage(message: any) { this.messages.push(message); } }
  const worker=new BusyWorker();
  const pool=new EnginePool(1,()=>worker as unknown as Worker,()=>Promise.resolve({} as WebAssembly.Module));
  const results=Promise.allSettled([pool.run({action:"execute",request:{operation:"evaluate"}}),pool.run({action:"execute",request:{operation:"evaluate"}})]);
  await Promise.resolve();await Promise.resolve();
  pool.dispose();
  expect((await results).every(r=>r.status==="rejected")).toBe(true);
  expect(worker.messages.filter(m=>m.action==="execute")).toHaveLength(1);
  await expect(pool.run({action:"execute",request:{operation:"evaluate"}})).rejects.toThrow("disposed");
});

test("worker construction and synchronous module failures release work and permit retry", async () => {
  let attempts=0;
  const pool=new EnginePool(1,()=>{if(attempts++===0)throw new Error("construction failed");return new FakeWorker() as unknown as Worker;},()=>Promise.resolve({} as WebAssembly.Module));
  await expect(pool.run({action:"execute",request:{operation:"evaluate"}})).rejects.toThrow("construction failed");
  expect(await pool.run({action:"execute",request:{operation:"evaluate"}})).toBe("execute");pool.dispose();
  const workers:FakeWorker[]=[];let loads=0;
  const second=new EnginePool(1,()=>{const w=new FakeWorker();workers.push(w);return w as unknown as Worker;},()=>{if(loads++===0)throw new Error("module failed");return Promise.resolve({} as WebAssembly.Module);});
  await expect(second.run({action:"execute",request:{operation:"evaluate"}})).rejects.toThrow("module failed");
  expect(workers[0].terminated).toBe(true);
  expect(await second.run({action:"execute",request:{operation:"evaluate"}})).toBe("execute");second.dispose();
});

test("sampling prefers idle workers that already own the requested document", async () => {
  const workers:FakeWorker[]=[];
  const pool=new EnginePool(2,()=>{const w=new FakeWorker();workers.push(w);return w as unknown as Worker;},()=>Promise.resolve({} as WebAssembly.Module));
  await Promise.all([pool.run({action:"sample",key:"a",prepared:{},ids:["a"],viewport:{}},2),pool.run({action:"sample",key:"b",prepared:{},ids:["b"],viewport:{}},2)]);
  const counts=workers.map(w=>w.messages.length);
  await pool.run({action:"sample",key:"b",prepared:{},ids:["b"],viewport:{}});
  expect(workers[0].messages.length).toBe(counts[0]);
  expect(workers[1].messages.length).toBe(counts[1]+1);
  expect(workers[1].messages.at(-1).prepared).toBeUndefined();pool.dispose();
});

test("a failed document installation invalidates the worker's remembered key", async () => {
  class InstallingWorker extends FakeWorker {
    failNext=false;
    postMessage(message:any) {
      this.messages.push(message);
      if(message.action!=="init")queueMicrotask(()=>this.onmessage?.({data:this.failNext
        ? (this.failNext=false,{id:message.id,error:"invalid plan"}) : {id:message.id,result:"sample"}} as MessageEvent));
    }
  }
  const worker=new InstallingWorker();
  const pool=new EnginePool(1,()=>worker as unknown as Worker,()=>Promise.resolve({} as WebAssembly.Module));
  const message={action:"sample" as const,key:"a",prepared:{},ids:["g"],viewport:{}};
  await pool.run(message);
  worker.failNext=true;
  await expect(pool.run({...message,key:"b"})).rejects.toThrow("invalid plan");
  await pool.run(message);
  expect(worker.messages.at(-1).prepared).toEqual({});pool.dispose();
});

test("point queries jump ahead of queued background tiles while retaining interactive FIFO order", async () => {
  class DeferredWorker extends FakeWorker {
    postMessage(message: any) { this.messages.push(message); }
    finish() {
      const message = this.messages.at(-1);
      this.onmessage?.({ data: { id: message.id, result: message.request.operation } } as MessageEvent);
    }
  }
  const worker = new DeferredWorker();
  const pool = new EnginePool(1, () => worker as unknown as Worker, () => Promise.resolve({} as WebAssembly.Module));
  const send = (operation: string, priority = false) => pool.run({ action: "execute", request: { operation } }, 1, undefined, priority);
  const pending = [send("active"), send("tile1"), send("tile2"), send("points1", true), send("points2", true)];
  const tick = async () => { await Promise.resolve(); await Promise.resolve(); };
  try {
    await tick();
    for (const operation of ["active", "points1", "points2", "tile1", "tile2"]) {
      expect(worker.messages.at(-1).request.operation).toBe(operation);
      worker.finish(); await tick();
    }
    expect(await Promise.all(pending)).toEqual(["active", "tile1", "tile2", "points1", "points2"]);
  } finally { pool.dispose(); }
});

/** Acknowledges init after a fixed startup time; jobs finish only when told to. */
class ManualWorker extends FakeWorker {
  constructor(private startup: number) { super(); }
  postMessage(message: any) {
    this.messages.push(message);
    if (message.action === "init") setTimeout(() => this.onmessage?.({ data: { id: 0, ready: true } } as MessageEvent), this.startup);
  }
  finish(result: unknown = "done") {
    const message = this.messages.at(-1);
    this.onmessage?.({ data: { id: message.id, result } } as MessageEvent);
  }
}
const sleep = (ms: number) => new Promise(r => setTimeout(r, ms));

test("a cancelled job's worker is reused once it replies, keeping the document it installed", async () => {
  const workers: ManualWorker[] = [];
  const pool = new EnginePool(1, () => { const w = new ManualWorker(5); workers.push(w); return w as unknown as Worker; },
    () => Promise.resolve({} as WebAssembly.Module));
  try {
    const warm = pool.run({ action: "execute", request: { operation: "warm" } });
    await sleep(20); workers[0].finish(); await warm; // startup measured (~5 ms)
    const controller = new AbortController();
    const old = pool.run({ action: "sample", key: "a", prepared: { plan: "a" }, ids: ["g"], viewport: {} }, 1, controller.signal);
    await sleep(0);
    controller.abort();
    await expect(old).rejects.toMatchObject({ name: "AbortError" });
    const next = pool.run({ action: "sample", key: "a", prepared: { plan: "a" }, ids: ["g"], viewport: { x_min: 1 } });
    await sleep(0);
    workers[0].finish("stale"); // the obsolete reply is discarded
    await sleep(0);
    workers[0].finish("fresh");
    expect(await next).toBe("fresh");
    expect(workers).toHaveLength(1);
    expect(workers[0].terminated).toBe(false);
    // The stale job installed document "a", so the newer job did not resend it.
    expect(workers[0].messages.at(-1).prepared).toBeUndefined();
  } finally { pool.dispose(); }
});

test("a stale job is replaced after newer work waits one measured worker startup", async () => {
  const workers: ManualWorker[] = [];
  const pool = new EnginePool(1, () => { const w = new ManualWorker(15); workers.push(w); return w as unknown as Worker; },
    () => Promise.resolve({} as WebAssembly.Module));
  try {
    const warm = pool.run({ action: "execute", request: { operation: "warm" } });
    await sleep(30); workers[0].finish(); await warm;
    const controller = new AbortController();
    const old = pool.run({ action: "execute", request: { operation: "slow" } }, 1, controller.signal);
    await sleep(0);
    controller.abort();
    await expect(old).rejects.toMatchObject({ name: "AbortError" });
    const next = pool.run({ action: "execute", request: { operation: "next" } });
    await sleep(2);
    expect(workers[0].terminated).toBe(false); // still within the startup window
    await sleep(40);
    expect(workers[0].terminated).toBe(true);
    expect(workers).toHaveLength(2);
    await sleep(20);
    workers[1].finish("next");
    expect(await next).toBe("next");
  } finally { pool.dispose(); }
});
