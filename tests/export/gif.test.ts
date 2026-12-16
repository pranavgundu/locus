import { expect, test } from "bun:test";
import { GifEncoder, lzw, quantize } from "../../src/graph/gif";

/** A reference GIF reader: frames as palette-resolved RGB, plus the delays and loop flag. */
function decode(gif: Uint8Array) {
  const view = new DataView(gif.buffer, gif.byteOffset);
  expect(String.fromCharCode(...gif.slice(0, 6))).toBe("GIF89a");
  const width = view.getUint16(6, true), height = view.getUint16(8, true);
  let at = 13 + (gif[10] & 0x80 ? 3 * 2 ** ((gif[10] & 7) + 1) : 0);
  const frames: { rgb: Uint8Array; delay: number }[] = [];
  let loop = false, delay = 0;
  while (gif[at] !== 0x3b) {
    if (gif[at] === 0x21) {
      const label = gif[at + 1]; at += 2;
      if (label === 0xf9) delay = view.getUint16(at + 2, true);
      if (label === 0xff && String.fromCharCode(...gif.slice(at + 1, at + 12)) === "NETSCAPE2.0") loop = true;
      while (gif[at]) at += gif[at] + 1;
      at++;
    } else if (gif[at] === 0x2c) {
      const flags = gif[at + 9]; at += 10;
      const size = 3 * 2 ** ((flags & 7) + 1), table = gif.slice(at, at + size); at += size;
      const minBits = gif[at++];
      const data: number[] = [];
      while (gif[at]) { data.push(...gif.slice(at + 1, at + 1 + gif[at])); at += gif[at] + 1; }
      at++;
      const indices = unlzw(Uint8Array.from(data), minBits, width * height);
      const rgb = new Uint8Array(width * height * 3);
      indices.forEach((v, i) => rgb.set(table.subarray(v * 3, v * 3 + 3), i * 3));
      frames.push({ rgb, delay });
    } else throw new Error("bad block " + gif[at]);
  }
  return { width, height, frames, loop };
}

function unlzw(data: Uint8Array, minBits: number, count: number): number[] {
  const clear = 1 << minBits, end = clear + 1;
  let table: number[][] = [], size = minBits + 1, acc = 0, nbits = 0, pos = 0, prev: number[] | null = null;
  const reset = () => { table = Array.from({ length: end + 1 }, (_, i) => i < clear ? [i] : []); size = minBits + 1; prev = null; };
  reset();
  const out: number[] = [];
  while (out.length < count) {
    while (nbits < size) { acc |= data[pos++] << nbits; nbits += 8; }
    const code = acc & ((1 << size) - 1); acc >>>= size; nbits -= size;
    if (code === clear) { reset(); continue; }
    if (code === end) break;
    let entry: number[];
    if (code < table.length) entry = table[code];
    else if (prev) entry = [...prev, prev[0]];
    else throw new Error("bad code");
    out.push(...entry);
    if (prev && table.length < 4096) table.push([...prev, entry[0]]);
    if (table.length === 1 << size && size < 12) size++;
    prev = entry;
  }
  return out;
}

const image = (w: number, h: number, color: (x: number, y: number) => [number, number, number]) => {
  const px = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) px.set([...color(x, y), 255], (y * w + x) * 4);
  return px;
};
const close = (a: Uint8Array, b: Uint8ClampedArray, tolerance: number) => {
  let worst = 0;
  for (let i = 0; i < a.length / 3; i++) for (let c = 0; c < 3; c++) worst = Math.max(worst, Math.abs(a[i * 3 + c] - b[i * 4 + c]));
  return worst <= tolerance;
};

test("LZW round-trips long and repetitive data across table resets", () => {
  for (const make of [(i: number) => i % 7, (i: number) => (i * 2654435761 >>> 0) % 256, () => 3]) {
    const data = Uint8Array.from({ length: 30000 }, (_, i) => make(i));
    expect(Uint8Array.from(unlzw(lzw(data, 8), 8, data.length))).toEqual(data);
  }
});

test("quantizing keeps a few flat colors exact", () => {
  const w = 21, h = 10, colors: [number, number, number][] = [[255, 255, 255], [199, 68, 64], [0, 0, 0]];
  const px = image(w, h, (x) => colors[x % 3]);
  const { palette, indices } = quantize(px, w * h);
  for (let i = 0; i < w * h; i++) expect([...palette.subarray(indices[i] * 3, indices[i] * 3 + 3)]).toEqual(colors[i % 3]);
});

test("a gradient quantizes within a few levels of the original", () => {
  const w = 64, h = 64, px = image(w, h, (x, y) => [x * 4, y * 4, (x + y) * 2]);
  const gif = new GifEncoder(w, h, 30);
  gif.addFrame(px);
  const { frames } = decode(gif.finish());
  expect(close(frames[0].rgb, px, 12)).toBe(true);
});

test("frames, size, loop flag and timing survive an encode and decode", () => {
  const w = 33, h = 21, gif = new GifEncoder(w, h, 30, true);
  const a = image(w, h, (x) => (x < 10 ? [255, 255, 255] : [45, 112, 179]));
  const b = image(w, h, (_, y) => (y < 10 ? [0, 0, 0] : [250, 126, 25]));
  gif.addFrame(a); gif.addFrame(b); gif.addFrame(a);
  const out = decode(gif.finish());
  expect([out.width, out.height, out.frames.length, out.loop]).toEqual([w, h, 3, true]);
  expect(close(out.frames[0].rgb, a, 0)).toBe(true);
  expect(close(out.frames[1].rgb, b, 0)).toBe(true);
  expect(close(out.frames[2].rgb, a, 0)).toBe(true);
  // 30 fps is 3.33 cs per frame: delays alternate so 3 frames last 10 cs.
  expect(out.frames.reduce((n, f) => n + f.delay, 0)).toBe(10);
});

test("a GIF without looping omits the loop extension, and delays never drop under 2 cs", () => {
  const gif = new GifEncoder(2, 2, 60, false);
  gif.addFrame(image(2, 2, () => [1, 2, 3]));
  const out = decode(gif.finish());
  expect(out.loop).toBe(false);
  expect(out.frames[0].delay).toBe(2);
});
