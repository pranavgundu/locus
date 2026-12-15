import type { WorkerMessage, WorkerResponse } from "./protocol";
import { unpackMeasured as unpack } from "./transfer";

type Job = {
  priority: boolean;
  message: WorkerMessage;
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
  cleanup: () => void;
  /** Receives the engine time of a finished sample job. */
  timing?: (ms: number) => void;
  /** The attempt in flight was sent a delta instead of the plan. */
  sentDelta?: boolean;
  /** A failed delta was already retried with the whole plan. */
  retried?: boolean;
};
type Slot = {
  worker: Worker;
  ready: Promise<void>;
  job: Job | null;
  id: number;
  key: string | null;
  /** A cancelled job still running: its caller has moved on, its reply is discarded. */
  stale: Job | null;
  staleSince: number;
  /** When the worker began instantiating the module, to measure startup cost. */
  started: number;
  /** Whether the current job's message has reached the worker. */
  posted: boolean;
  /** Why the engine panicked, once the worker has said so. */
  panic?: string;
};

const now = () => (typeof performance === "undefined" ? Date.now() : performance.now());

/** Work stealing at the job level, with independent WASM memories and shared compiled code. */
export class EnginePool {
  private slots: Slot[] = [];
  private queue: Job[] = [];
  private sequence = 0;
  private capacity = 1;
  private disposed = false;
  /** Measured cost of bringing up a worker (thread + module instance), smoothed. */
  private startup: number | null = null;
  private reaper: ReturnType<typeof setTimeout> | undefined;
  constructor(
    readonly limit: number,
    private readonly create: () => Worker,
    private readonly module: () => Promise<WebAssembly.Module>,
  ) {
    if (!Number.isInteger(limit) || limit < 1)
      throw new RangeError("Worker limit must be a positive integer");
  }
  get size() {
    return this.slots.length;
  }
  /** Smoothed cost in ms of bringing up a worker, once one has been measured. */
  get startupCost() {
    return this.startup;
  }
  /** Starts one worker ahead of the first request, so compiling and instantiating
   * the engine overlaps page startup instead of following it. */
  warm() {
    if (this.disposed || this.slots.length) return;
    try {
      this.add();
    } catch {
      // The first real request reports the failure.
    }
  }
  run<T>(
    message: WorkerMessage,
    concurrency = 1,
    signal?: AbortSignal,
    priority = false,
    timing?: (ms: number) => void,
  ): Promise<T> {
    if (this.disposed)
      return Promise.reject(new Error("Calculation pool disposed"));
    if (signal?.aborted)
      return Promise.reject(
        new DOMException("Calculation cancelled", "AbortError"),
      );
    const requested = Number.isFinite(concurrency)
      ? Math.max(1, Math.floor(concurrency))
      : 1;
    this.capacity = Math.max(this.capacity, Math.min(this.limit, requested));
    return new Promise((resolve, reject) => {
      const abort = () => {
        const index = this.queue.indexOf(job);
        if (index >= 0) this.queue.splice(index, 1);
        else {
          const slot = this.slots.find((slot) => slot.job === job);
          if (!slot) return;
          slot.job = null;
          // Synchronous WASM cannot observe a JS message while it runs. Rather
          // than killing it (which discards the worker's installed document and
          // costs a fresh instance), let it finish and drop the reply; reap()
          // terminates it only if newer work would otherwise wait too long.
          // A job never sent (worker still starting) simply frees the slot.
          if (slot.posted) {
            slot.stale = job;
            slot.staleSince = now();
          }
        }
        job.cleanup();
        job.reject(new DOMException("Calculation cancelled", "AbortError"));
        // Let all listeners for this generation remove their jobs first.
        queueMicrotask(() => this.dispatch());
      };
      const job: Job = {
        priority,
        message,
        timing,
        resolve: (value) => resolve(value as T),
        reject,
        cleanup: () => signal?.removeEventListener("abort", abort),
      };
      signal?.addEventListener("abort", abort, { once: true });
      const before = priority ? this.queue.findIndex(queued => !queued.priority) : -1;
      if (before >= 0) this.queue.splice(before, 0, job); else this.queue.push(job);
      this.dispatch();
    });
  }
  private add() {
    const worker = this.create();
    let loading: Promise<WebAssembly.Module>;
    try {
      loading = this.module();
    } catch (error) {
      loading = Promise.reject(error);
    }
    const slot: Slot = { worker, ready: Promise.resolve(), job: null, id: 0, key: null, stale: null, staleSince: 0, started: 0, posted: false };
    const ready = loading.then((module) => {
      slot.started = now();
      worker.postMessage({ action: "init", module });
    });
    slot.ready = ready;
    // A failed module load drops the slot at once, rather than letting the next job be dispatched to
    // it and rejected. This also consumes the rejection (no unhandled rejection).
    void ready.catch((error) => this.fail(slot, error instanceof Error ? error : new Error(String(error))));
    this.slots.push(slot);
    worker.onmessage = ({ data }: MessageEvent<WorkerResponse>) => {
      if (data.initError !== undefined) {
        this.fail(slot, new Error(data.initError));
        return;
      }
      if (data.panic !== undefined) {
        slot.panic = data.panic;
        return;
      }
      if (data.ready) {
        const cost = now() - slot.started;
        this.startup = this.startup === null ? cost : 0.75 * this.startup + 0.25 * cost;
        return;
      }
      if (slot.stale && slot.id === data.id) {
        // The worker installed this job's document (or failed to); keep its key truthful.
        if (slot.stale.message.action !== "execute")
          slot.key = data.held !== undefined ? data.held
            : data.error === undefined ? slot.stale.message.key : null;
        slot.stale = null;
        this.dispatch();
        return;
      }
      if (!slot.job || slot.id !== data.id) return;
      const job = slot.job;
      slot.job = null;
      // What the worker says it holds is the truth: a prepare that fell back or a
      // failed install leaves it holding nothing, even when the job succeeded.
      if (job.message.action !== "execute")
        slot.key = data.held !== undefined ? data.held
          : data.error === undefined ? job.message.key : null;
      if (data.error !== undefined) {
        if (job.sentDelta && !job.retried && job.message.action === "sample" && job.message.prepared !== undefined) {
          // The worker could not apply the delta; send the whole plan once rather than fail.
          job.retried = true;
          job.sentDelta = false;
          job.message = { ...job.message, delta: undefined };
          slot.key = null;
          this.queue.unshift(job);
          this.dispatch();
          return;
        }
        job.cleanup();
        job.reject(new Error(data.error));
      } else {
        job.cleanup();
        try {
          if (data.elapsed !== undefined) job.timing?.(data.elapsed);
          job.resolve(unpack(data.result));
        } catch (error) {
          job.reject(error instanceof Error ? error : new Error(String(error)));
        }
      }
      this.dispatch();
    };
    worker.onerror = (event) =>
      this.fail(slot, new Error(slot.panic ? `The engine hit an internal error (${slot.panic.replace(/\s+/g, " ").trim()})` : event.message || "Calculation worker failed"));
    worker.onmessageerror = () =>
      this.fail(
        slot,
        new Error("Calculation worker returned an unreadable message"),
      );
  }
  private dispatch() {
    if (this.disposed) return;
    const busy = this.slots.filter((slot) => slot.job || slot.stale).length;
    try {
      while (
        this.queue.length &&
        this.slots.length < Math.min(this.capacity, busy + this.queue.length)
      )
        this.add();
    } catch (error) {
      const failure = error instanceof Error ? error : new Error(String(error));
      for (const job of this.queue.splice(0)) {
        job.cleanup();
        job.reject(failure);
      }
      return;
    }
    const idle = this.slots.filter((slot) => !slot.job && !slot.stale);
    while (idle.length && this.queue.length) {
      const job = this.queue.shift()!;
      // Preserve FIFO while choosing a worker that already owns this document, or
      // failing that one holding the plan a delta applies to. A new plan goes to a
      // worker that holds some plan, which it can turn into the new one.
      const message = job.message;
      let warm = -1;
      if (message.action === "sample") {
        warm = idle.findIndex((slot) => slot.key === message.key);
        if (warm < 0 && message.delta) warm = idle.findIndex((slot) => slot.key === message.delta!.base);
      } else if (message.action === "prepare") warm = idle.findIndex((slot) => slot.key !== null);
      const [slot] = idle.splice(warm >= 0 ? warm : 0, 1);
      slot.job = job;
      slot.posted = false;
      const id = (slot.id = ++this.sequence);
      void slot.ready.then(
        () => {
          if (slot.job !== job) return;
          const message = job.message;
          // Only install a document on a worker when it has changed. Camera
          // updates send just viewport bounds and assigned row IDs; a worker
          // holding the previous plan gets only what changed since.
          const withDelta = message.action === "sample" && !!message.delta && slot.key !== message.key && slot.key === message.delta.base;
          job.sentDelta = withDelta;
          const payload =
            message.action !== "sample"
              ? message
              : slot.key === message.key
                ? { ...message, prepared: undefined, preparedJson: undefined, delta: undefined }
                : withDelta
                  ? { ...message, prepared: undefined, preparedJson: undefined }
                  // The text replaces the object, so the worker receives the plan once.
                  : { ...message, prepared: message.preparedJson === undefined ? message.prepared : undefined, delta: undefined };
          try {
            slot.worker.postMessage({ id, ...payload });
            slot.posted = true;
          } catch (error) {
            this.fail(
              slot,
              error instanceof Error ? error : new Error(String(error)),
            );
          }
        },
        (error) =>
          this.fail(
            slot,
            error instanceof Error ? error : new Error(String(error)),
          ),
      );
    }
    this.reap();
  }
  /** Newer work is waiting only on workers finishing cancelled jobs. Waiting for
   * a reply costs time; replacing a worker costs one startup. Wait up to one
   * measured startup, then replace the longest-running stale worker: never more
   * than twice the better choice (the ski-rental bound), whatever a job's length. */
  private reap() {
    clearTimeout(this.reaper);
    this.reaper = undefined;
    if (!this.queue.length || this.slots.some((slot) => !slot.job && !slot.stale)) return;
    const stale = this.slots.filter((slot) => slot.stale);
    if (!stale.length) return;
    const oldest = stale.reduce((a, b) => (b.staleSince < a.staleSince ? b : a));
    const wait = oldest.staleSince + (this.startup ?? 0) - now();
    if (wait > 0) {
      this.reaper = setTimeout(() => this.reap(), wait);
      return;
    }
    oldest.worker.terminate();
    this.slots = this.slots.filter((slot) => slot !== oldest);
    this.dispatch();
  }
  private fail(slot: Slot, error: Error) {
    if (!this.slots.includes(slot)) return;
    slot.worker.terminate();
    this.slots = this.slots.filter((s) => s !== slot);
    slot.job?.cleanup();
    slot.job?.reject(error);
    slot.job = null;
    slot.stale = null;
    if (!this.slots.length) {
      // Fail queued requests as well; the next user action may retry cleanly.
      for (const job of this.queue.splice(0)) {
        job.cleanup();
        job.reject(error);
      }
    } else this.dispatch();
  }
  dispose() {
    this.disposed = true;
    this.capacity = 0;
    clearTimeout(this.reaper);
    const error = new Error("Calculation pool disposed");
    for (const job of this.queue.splice(0)) {
      job.cleanup();
      job.reject(error);
    }
    for (const slot of [...this.slots]) this.fail(slot, error);
  }
}
