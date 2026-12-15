/** Packed numeric records that turn into `{x, y}` objects only when read.
 *
 * The worker sends dense curves as one Float64Array. Building the objects costs
 * main-thread time and memory, and rows that are hidden, cached or never drawn
 * never need them. `unpack` therefore leaves a getter where the array belongs;
 * the first read builds it (same keys, same order, same values as before) and
 * replaces the getter with a plain data property.
 */

/** Set false to materialise everything on arrival (A/B for the lazy path). */
export const LAZY_POINTS = true;
/** Arrays with more packed elements than this are materialised eagerly: that many
 * accessor slots would push the array into slow dictionary mode. */
export const LAZY_MAX_ELEMENTS = 4096;

let trace: boolean | undefined;
const tracing = () =>
  (trace ??= typeof location !== "undefined" && /[?&]perf\b/.test(location.search) && typeof performance?.measure === "function");
/** Force `performance.measure` reporting on or off (tests). */
export const setTrace = (on: boolean | undefined) => { trace = on; };

/** Record a timed span as a `performance.measure` the bench reads (only under `?perf`). */
export function measure(name: string, start: number, bytes: number, objects: number) {
  if (!tracing()) return;
  try { performance.measure(name, { start, end: performance.now(), detail: { bytes, objects } }); } catch { /* no user timing */ }
}

/** `tuple`: items were arrays of `tuple` records (keys) or of plain numbers (no keys). */
export class PointBuffer {
  constructor(readonly keys: string[], readonly data: Float64Array, readonly tuple = 0) {}
  get stride() { return this.keys.length || 1; }
  /** Number of records (or tuples). */
  get length() { return this.data.length / this.stride / (this.tuple || 1); }
  /** Plain-object records, the shape consumers have always received. */
  materialize(): unknown[] {
    const items = this.keys.length ? records(this.keys, this.data) : Array.from(this.data);
    if (!this.tuple) return items;
    const out = new Array(items.length / this.tuple);
    for (let i = 0; i < out.length; i++) out[i] = items.slice(i * this.tuple, (i + 1) * this.tuple);
    return out;
  }
}

/** Objects created by `records`, for instrumentation. */
export const objectCount = (b: PointBuffer) => (b.keys.length ? b.data.length / b.keys.length : 0);

export function records(keys: string[], data: Float64Array) {
  const width = keys.length, count = data.length / width, out = new Array(count);
  // The engine's point types get object literals, about 3x faster to build than
  // computed keys; any other record shape takes the general path below.
  const shape = keys.join();
  if (shape === "x,y") {
    for (let i = 0, j = 0; i < count; i++, j += 2) out[i] = { x: data[j], y: data[j + 1] };
  } else if (shape === "x,y,z") {
    for (let i = 0, j = 0; i < count; i++, j += 3) out[i] = { x: data[j], y: data[j + 1], z: data[j + 2] };
  } else if (width === 2) {
    const [a, b] = keys;
    for (let i = 0, j = 0; i < count; i++, j += 2) out[i] = { [a]: data[j], [b]: data[j + 1] };
  } else if (width === 3) {
    const [a, b, c] = keys;
    for (let i = 0, j = 0; i < count; i++, j += 3) out[i] = { [a]: data[j], [b]: data[j + 1], [c]: data[j + 2] };
  } else {
    for (let i = 0; i < count; i++) {
      const item: Record<string, number> = {};
      for (let k = 0; k < width; k++) item[keys[k]] = data[i * width + k];
      out[i] = item;
    }
  }
  return out;
}

/** Running totals, so a caller can diff them around a span. */
export const totals = { bytes: 0, objects: 0 };

/** Build the array now, timing it. */
export function materialize(buffer: PointBuffer, name = "locus:materialize"): unknown[] {
  const start = tracing() ? performance.now() : 0;
  const out = buffer.materialize();
  totals.objects += objectCount(buffer);
  if (start) measure(name, start, buffer.data.byteLength, objectCount(buffer));
  return out;
}

/** Define `target[key]` as the buffer's array, built on first read. Writes replace it. */
const lazyGetters = new WeakMap<Function, PointBuffer>();

/** `target[key].length` without building a still-lazy array; reading any other value as usual. */
export function lengthOf(target: unknown, key: string | number): number {
  if (target == null) return 0;
  const getter = Object.getOwnPropertyDescriptor(target, key)?.get;
  const buffer = getter && lazyGetters.get(getter);
  if (buffer) return buffer.length;
  return ((target as Record<string | number, { length?: number } | null | undefined>)[key]?.length) ?? 0;
}

export function defineLazy(target: object, key: string | number, buffer: PointBuffer) {
  const settle = (value: unknown) =>
    Object.defineProperty(target, key, { value, writable: true, enumerable: true, configurable: true });
  const get = function () { const value = materialize(buffer); settle(value); return value; };
  lazyGetters.set(get, buffer);
  Object.defineProperty(target, key, {
    configurable: true,
    enumerable: true,
    get,
    set(value) { settle(value); },
  });
}
