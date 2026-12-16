import { expect, test } from "bun:test";
import { WebmMuxer } from "../../src/graph/webm";

/** Walk EBML elements: id, size and body, enough to check the structure. */
function walk(data: Uint8Array, start = 0, end = data.length): { id: string; body: Uint8Array; at: number }[] {
  const out = [];
  for (let at = start; at < end;) {
    let idLength = 1; while (!(data[at] & (0x80 >> (idLength - 1)))) idLength++;
    const id = [...data.slice(at, at + idLength)].map(b => b.toString(16).padStart(2, "0")).join("");
    at += idLength;
    let sizeLength = 1; while (!(data[at] & (0x80 >> (sizeLength - 1)))) sizeLength++;
    let size = data[at] & (0xff >> sizeLength);
    for (let i = 1; i < sizeLength; i++) size = size * 256 + data[at + i];
    at += sizeLength;
    out.push({ id, body: data.slice(at, at + size), at });
    at += size;
  }
  return out;
}

test("the muxer writes an EBML header, segment info, a track and clusters of blocks", () => {
  const mux = new WebmMuxer(640, 480, "vp9");
  const frame = (n: number) => Uint8Array.from([n, n, n]);
  for (let i = 0; i < 70; i++) mux.add(frame(i), Math.round(i * 1000 / 30), i % 30 === 0);
  const file = mux.finish(33);
  const top = walk(file);
  expect(top.map(e => e.id)).toEqual(["1a45dfa3", "18538067"]);
  expect(new TextDecoder().decode(walk(top[0].body).find(e => e.id === "4282")!.body)).toBe("webm");
  const segment = walk(top[1].body);
  expect(segment.map(e => e.id)).toEqual(["1549a966", "1654ae6b", "1f43b675", "1f43b675", "1f43b675"]);
  const track = walk(walk(segment[1].body)[0].body);
  expect(new TextDecoder().decode(track.find(e => e.id === "86")!.body)).toBe("V_VP9");
  const video = walk(track.find(e => e.id === "e0")!.body);
  expect(video.map(e => [e.id, e.body.reduce((n, b) => n * 256 + b, 0)])).toEqual([["b0", 640], ["ba", 480]]);
  // 70 frames over three key-frame clusters (30, 30, 10), each block keeping its payload.
  const clusters = segment.slice(2).map(c => walk(c.body));
  expect(clusters.map(c => c.length)).toEqual([31, 31, 11]);
  const first = clusters[0][1];
  expect([first.id, [...first.body]]).toEqual(["a3", [0x81, 0, 0, 0x80, 0, 0, 0]]);
  // Duration is the last frame's time plus its length, in milliseconds.
  const duration = new DataView(walk(segment[0].body).find(e => e.id === "4489")!.body.buffer.slice(0) ).getFloat64(0);
  expect(duration).toBe(Math.round(69 * 1000 / 30) + 33);
});

test("a long run without key frames still opens new clusters before the 16-bit offset overflows", () => {
  const mux = new WebmMuxer(2, 2, "vp8");
  for (let i = 0; i < 5; i++) mux.add(Uint8Array.of(1), i * 20000, i === 0);
  const clusters = walk(walk(mux.finish(1))[1].body).filter(e => e.id === "1f43b675");
  expect(clusters.length).toBeGreaterThan(1);
});
