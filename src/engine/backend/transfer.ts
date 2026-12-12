/** Worker → UI transport for large results.
 *
 * Structured clone rebuilds every object of a message on the receiving thread,
 * and the UI thread pays for it: a scene of dense curves is hundreds of
 * thousands of `{x, y}` records. Runs of same-shaped records whose fields are
 * all numbers are packed into a Float64Array that moves without copying, and
 * rebuilt with the same keys, order and values on arrival. Anything that does
 * not match that shape exactly travels unchanged, so `unpack(pack(v))` is
 * structurally identical to `v` for every JSON value.
 */

import { LAZY_MAX_ELEMENTS, LAZY_POINTS, PointBuffer, defineLazy, materialize, measure, totals } from "./point-buffer";

const PACKED = "__locusPackedRecords";
/** Below this, rebuilding records costs about as much as cloning them. */
const MIN_RECORDS = 32;

/** `tuple`: each item was an array of `tuple` records (triangles) or, with no
 * keys, of `tuple` plain numbers (colors). */
type Packed = { [PACKED]: string[]; data: Float64Array; tuple?: number };

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value) && !ArrayBuffer.isView(value);

/** Arrays of equal-length arrays: of same-shaped numeric records, or of numbers. */
function packTuples(array: unknown[]): Packed | null {
  const first = array[0];
  if (!Array.isArray(first) || !first.length) return null;
  const tuple = first.length;
  if (typeof first[0] === "number") {
    const data = new Float64Array(array.length * tuple);
    for (let i = 0; i < array.length; i++) {
      const item = array[i];
      if (!Array.isArray(item) || item.length !== tuple) return null;
      for (let k = 0; k < tuple; k++) {
        const value = item[k];
        if (typeof value !== "number") return null;
        data[i * tuple + k] = value;
      }
    }
    return { [PACKED]: [], data, tuple };
  }
  if (!isRecord(first[0])) return null;
  const flat: unknown[] = [];
  for (const item of array) {
    if (!Array.isArray(item) || item.length !== tuple) return null;
    for (const record of item) flat.push(record);
  }
  const packed = packRecords(flat);
  return packed && { ...packed, tuple };
}

function packRecords(array: unknown[]): Packed | null {
  const first = array[0];
  if (!isRecord(first)) return null;
  const keys = Object.keys(first);
  if (!keys.length || keys.includes(PACKED) || keys.includes("__proto__")) return null;
  const width = keys.length, data = new Float64Array(array.length * width);
  for (let i = 0; i < array.length; i++) {
    const item = array[i];
    if (!isRecord(item)) return null;
    const own = Object.keys(item);
    if (own.length !== width) return null;
    for (let k = 0; k < width; k++) {
      if (own[k] !== keys[k]) return null;
      const value = item[keys[k]];
      if (typeof value !== "number") return null;
      data[i * width + k] = value;
    }
  }
  return { [PACKED]: keys, data };
}

/** Replace numeric record runs with packed buffers, in place (the sender owns the
 * value and gives it up); their memory is added to `transfer`. */
export function pack(value: unknown, transfer: Transferable[] = []): unknown {
  if (Array.isArray(value)) {
    if (value.length >= MIN_RECORDS) {
      const packed = packRecords(value) ?? packTuples(value);
      if (packed) {
        transfer.push(packed.data.buffer);
        return packed;
      }
    }
    for (let i = 0; i < value.length; i++) value[i] = pack(value[i], transfer);
    return value;
  }
  if (!isRecord(value)) return value;
  for (const key of Object.keys(value)) value[key] = pack(value[key], transfer);
  return value;
}

const isPacked = (value: unknown): value is Record<string, unknown> =>
  isRecord(value) && Array.isArray(value[PACKED]) && value.data instanceof Float64Array;

const bufferOf = (value: Record<string, unknown>) =>
  (totals.bytes += (value.data as Float64Array).byteLength, new PointBuffer(value[PACKED] as string[], value.data as Float64Array, typeof value.tuple === "number" ? value.tuple : 0));

/** Inverse of `pack`, in place: the message is owned by the receiver. Packed arrays
 * that sit in a record or array come back as lazy properties (see point-buffer.ts);
 * the value is structurally identical to the eager result either way. */
export function unpack(value: unknown): unknown {
  if (isPacked(value)) return materialize(bufferOf(value), "locus:materialize");
  if (Array.isArray(value)) {
    let packed = 0;
    if (LAZY_POINTS) for (let i = 0; i < value.length && packed <= LAZY_MAX_ELEMENTS; i++) if (isPacked(value[i])) packed++;
    const lazy = LAZY_POINTS && packed <= LAZY_MAX_ELEMENTS;
    for (let i = 0; i < value.length; i++) {
      const item = value[i];
      if (lazy && isPacked(item)) defineLazy(value, i, bufferOf(item));
      else value[i] = unpack(item);
    }
    return value;
  }
  if (!isRecord(value)) return value;
  for (const key of Object.keys(value)) {
    const item = value[key];
    if (LAZY_POINTS && isPacked(item)) defineLazy(value, key, bufferOf(item));
    else value[key] = unpack(item);
  }
  return value;
}

/** `unpack` for worker results, reporting its main-thread cost as `locus:unpack`. */
export function unpackMeasured(value: unknown): unknown {
  const start = performance.now(), bytes = totals.bytes, objects = totals.objects;
  const out = unpack(value);
  measure("locus:unpack", start, totals.bytes - bytes, totals.objects - objects);
  return out;
}
