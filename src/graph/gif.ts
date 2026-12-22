/** A small GIF89a encoder: per-frame median-cut palette, LZW, looping. No dependencies. */

const BITS = 5; // colors are grouped by their top 5 bits per channel while building a palette
const KEYS = 1 << (3 * BITS);

type Box = { keys: number[]; lo: number; hi: number };

/** Reduce RGBA pixels to at most 256 colors. Returns the palette (rgb triples) and one index per pixel. */
export function quantize(rgba: Uint8ClampedArray | Uint8Array, pixels: number): { palette: Uint8Array; indices: Uint8Array } {
  const counts = new Uint32Array(KEYS);
  const sums = new Float64Array(KEYS * 3);
  const keyAt = new Uint16Array(pixels);
  for (let i = 0, p = 0; i < pixels; i++, p += 4) {
    const r = rgba[p], g = rgba[p + 1], b = rgba[p + 2];
    const key = ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3);
    keyAt[i] = key; counts[key]++;
    sums[key * 3] += r; sums[key * 3 + 1] += g; sums[key * 3 + 2] += b;
  }
  const present: number[] = [];
  for (let k = 0; k < KEYS; k++) if (counts[k]) present.push(k);
  const channel = (key: number, c: number) => c === 0 ? key >> 10 : c === 1 ? (key >> 5) & 31 : key & 31;
  const boxes: Box[] = [{ keys: present, lo: 0, hi: present.length }];
  const span = (b: Box) => {
    let best = 0, bestRange = -1;
    for (let c = 0; c < 3; c++) {
      let min = 31, max = 0;
      for (let i = b.lo; i < b.hi; i++) { const v = channel(b.keys[i], c); if (v < min) min = v; if (v > max) max = v; }
      if (max - min > bestRange) { bestRange = max - min; best = c; }
    }
    return { channel: best, range: bestRange };
  };
  while (boxes.length < 256) {
    // Split the box with the widest spread that still holds more than one color.
    let pick = -1, pickRange = 0, pickChannel = 0;
    for (let i = 0; i < boxes.length; i++) {
      if (boxes[i].hi - boxes[i].lo < 2) continue;
      const s = span(boxes[i]);
      if (s.range > pickRange) { pickRange = s.range; pick = i; pickChannel = s.channel; }
    }
    if (pick < 0) break;
    const b = boxes[pick];
    const part = b.keys.slice(b.lo, b.hi).sort((x, y) => channel(x, pickChannel) - channel(y, pickChannel));
    // Cut at the pixel-count median, keeping both halves non-empty.
    let total = 0; for (const k of part) total += counts[k];
    let run = 0, cut = 1;
    for (let i = 0; i < part.length - 1; i++) { run += counts[part[i]]; cut = i + 1; if (run * 2 >= total) break; }
    boxes[pick] = { keys: part, lo: 0, hi: cut };
    boxes.push({ keys: part, lo: cut, hi: part.length });
  }
  const palette = new Uint8Array(256 * 3);
  const index = new Uint8Array(KEYS);
  boxes.forEach((b, n) => {
    let w = 0, r = 0, g = 0, bl = 0;
    for (let i = b.lo; i < b.hi; i++) {
      const k = b.keys[i]; index[k] = n; w += counts[k];
      r += sums[k * 3]; g += sums[k * 3 + 1]; bl += sums[k * 3 + 2];
    }
    palette[n * 3] = Math.round(r / w); palette[n * 3 + 1] = Math.round(g / w); palette[n * 3 + 2] = Math.round(bl / w);
  });
  const indices = new Uint8Array(pixels);
  for (let i = 0; i < pixels; i++) indices[i] = index[keyAt[i]];
  return { palette, indices };
}

/** GIF's variable-width LZW. `minBits` is the initial code size (at least 2). */
export function lzw(indices: Uint8Array, minBits: number): Uint8Array {
  // Codes are at most 12 bits for each index, so the output never exceeds 1.5 bytes per pixel (plus clears).
  let out = new Uint8Array(Math.ceil(indices.length * 1.6) + 64), n = 0;
  const clear = 1 << minBits, end = clear + 1;
  let size = minBits + 1, next = end + 1, acc = 0, nbits = 0;
  const emit = (code: number) => {
    acc |= code << nbits; nbits += size;
    while (nbits >= 8) {
      if (n === out.length) { const grown = new Uint8Array(out.length * 2); grown.set(out); out = grown; }
      out[n++] = acc & 255; acc >>>= 8; nbits -= 8;
    }
  };
  const HASH = 8209;
  const hashKey = new Int32Array(HASH), hashCode = new Int32Array(HASH);
  const reset = () => { hashKey.fill(-1); size = minBits + 1; next = end + 1; };
  reset(); emit(clear);
  let prefix = indices[0];
  for (let i = 1; i < indices.length; i++) {
    const c = indices[i], key = (prefix << 8) | c;
    let h = (key * 2654435761 >>> 0) % HASH, found = -1;
    while (hashKey[h] !== -1) { if (hashKey[h] === key) { found = hashCode[h]; break; } h = (h + 1) % HASH; }
    if (found >= 0) { prefix = found; continue; }
    emit(prefix);
    if (next < 4096) {
      hashKey[h] = key; hashCode[h] = next++;
      if (next - 1 === (1 << size) && size < 12) size++;
    } else { emit(clear); reset(); }
    prefix = c;
  }
  emit(prefix); emit(end);
  if (nbits > 0) { if (n === out.length) { const grown = new Uint8Array(n + 1); grown.set(out); out = grown; } out[n++] = acc & 255; }
  return out.slice(0, n);
}

/** The fastest a GIF plays: browsers show delays under 2 centiseconds as 10. */
export const MAX_GIF_FPS = 50;

export class GifEncoder {
  private bytes = 0;
  private parts: Uint8Array[] = [];
  private frames = 0;
  private shown = 0;
  /** `fps` need not divide 100: frame delays are in whole centiseconds, so they alternate to keep the average. */
  constructor(readonly width: number, readonly height: number, private fps: number, loop = true) {
    const head = [0x47, 0x49, 0x46, 0x38, 0x39, 0x61, width & 255, width >> 8, height & 255, height >> 8, 0x00, 0, 0];
    this.push(head);
    // Netscape extension: loop count 0 means forever; leaving it out plays once.
    if (loop) this.push([0x21, 0xff, 0x0b, ...Array.from("NETSCAPE2.0", c => c.charCodeAt(0)), 3, 1, 0, 0, 0]);
  }
  private push(data: ArrayLike<number>) { const a = Uint8Array.from(data as ArrayLike<number>); this.parts.push(a); this.bytes += a.length; }
  get size() { return this.bytes; }

  addFrame(rgba: Uint8ClampedArray | Uint8Array) {
    const { width, height } = this;
    const { palette, indices } = quantize(rgba, width * height);
    // Frames always carry a full 256-entry local table, so the code size is fixed at 8.
    const bits = 8;
    // Browsers show delays under 2 cs as 10 cs, so a frame is never shorter than that.
    const due = Math.round((++this.frames * 100) / this.fps);
    const delay = Math.max(2, due - this.shown);
    this.shown += delay;
    this.push([0x21, 0xf9, 4, 0x04, delay & 255, delay >> 8, 0, 0]);
    this.push([0x2c, 0, 0, 0, 0, width & 255, width >> 8, height & 255, height >> 8, 0x80 | 7]);
    this.push(palette);
    this.push([bits]);
    const data = lzw(indices, bits);
    for (let i = 0; i < data.length; i += 255) {
      const n = Math.min(255, data.length - i);
      this.push([n]); this.push(data.subarray(i, i + n));
    }
    this.push([0]);
  }

  finish(): Uint8Array {
    this.push([0x3b]);
    const out = new Uint8Array(this.bytes);
    let at = 0;
    for (const p of this.parts) { out.set(p, at); at += p.length; }
    this.parts = [];
    return out;
  }
}
