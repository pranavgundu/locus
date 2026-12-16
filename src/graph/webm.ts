/** WebM video: a minimal muxer for encoded VP8/VP9 frames, and a WebCodecs encoder that feeds it. */

const bytes = (...parts: (number[] | Uint8Array)[]) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
};
/** EBML sizes are variable-length integers: the first byte's leading zeros give the length. */
const vint = (n: number) => {
  let length = 1;
  while (n >= 2 ** (7 * length) - 1) length++;
  const out = new Array<number>(length);
  for (let i = length - 1, v = n; i >= 0; i--, v = Math.floor(v / 256)) out[i] = v % 256;
  out[0] |= 1 << (8 - length);
  return out;
};
const el = (id: number[], ...body: (number[] | Uint8Array)[]) => {
  const data = bytes(...body);
  return bytes(id, vint(data.length), data);
};
const uint = (id: number[], v: number) => {
  const out: number[] = [];
  do { out.unshift(v % 256); v = Math.floor(v / 256); } while (v > 0);
  return el(id, out);
};
const text = (id: number[], s: string) => el(id, Array.from(s, c => c.charCodeAt(0)));
const float64 = (id: number[], v: number) => { const b = new Uint8Array(8); new DataView(b.buffer).setFloat64(0, v); return el(id, b); };

export type WebmCodec = "vp8" | "vp9";

export class WebmMuxer {
  private clusters: Uint8Array[] = [];
  private blocks: Uint8Array[] = [];
  private clusterStart = 0;
  private last = 0;
  constructor(readonly width: number, readonly height: number, private codec: WebmCodec) {}

  /** `ms` is the frame's presentation time; frames arrive in order. */
  add(data: Uint8Array, ms: number, key: boolean) {
    // A key frame opens a cluster; a block's time within it must fit 16 signed bits.
    if (key || ms - this.clusterStart > 30000 || !this.blocks.length && !this.clusters.length) this.flush(ms);
    const rel = ms - this.clusterStart;
    this.blocks.push(el([0xa3], [0x81, (rel >> 8) & 255, rel & 255, key ? 0x80 : 0], data));
    this.last = Math.max(this.last, ms);
  }
  private flush(next: number) {
    if (this.blocks.length) this.clusters.push(el([0x1f, 0x43, 0xb6, 0x75], uint([0xe7], this.clusterStart), ...this.blocks));
    this.blocks = [];
    this.clusterStart = next;
  }
  /** `frameMs` is the last frame's duration, which the file's length includes. */
  finish(frameMs: number): Uint8Array {
    this.flush(0);
    const header = el([0x1a, 0x45, 0xdf, 0xa3],
      uint([0x42, 0x86], 1), uint([0x42, 0xf7], 1), uint([0x42, 0xf2], 4), uint([0x42, 0xf3], 8),
      text([0x42, 0x82], "webm"), uint([0x42, 0x87], 4), uint([0x42, 0x85], 2));
    const info = el([0x15, 0x49, 0xa9, 0x66], uint([0x2a, 0xd7, 0xb1], 1e6), text([0x4d, 0x80], "Locus"), text([0x57, 0x41], "Locus"),
      float64([0x44, 0x89], this.last + frameMs));
    const tracks = el([0x16, 0x54, 0xae, 0x6b], el([0xae], uint([0xd7], 1), uint([0x73, 0xc5], 1), uint([0x83], 1),
      text([0x86], this.codec === "vp9" ? "V_VP9" : "V_VP8"),
      el([0xe0], uint([0xb0], this.width), uint([0xba], this.height))));
    const segment = el([0x18, 0x53, 0x80, 0x67], info, tracks, ...this.clusters);
    return bytes(header, segment);
  }
}

/** True where the browser can encode video frames (WebCodecs). */
export const webmSupported = () => typeof VideoEncoder === "function" && typeof VideoFrame === "function";

const CODECS: [WebmCodec, string][] = [["vp9", "vp09.00.10.08"], ["vp8", "vp8"]];

/** Encodes canvases into a WebM file, frame by frame, with exact timing (`1/fps` apart). */
export class WebmEncoder {
  private encoder!: VideoEncoder;
  private muxer!: WebmMuxer;
  private count = 0;
  private failure: Error | null = null;
  private constructor(private fps: number) {}

  static async create(width: number, height: number, fps: number): Promise<WebmEncoder | null> {
    if (!webmSupported()) return null;
    const self = new WebmEncoder(fps);
    const bitrate = Math.round(Math.min(20e6, Math.max(1e6, width * height * fps * 0.25)));
    for (const [codec, string] of CODECS) {
      const config: VideoEncoderConfig = { codec: string, width, height, bitrate, framerate: fps, latencyMode: "quality" };
      try { if (!(await VideoEncoder.isConfigSupported(config)).supported) continue; } catch { continue; }
      self.muxer = new WebmMuxer(width, height, codec);
      self.encoder = new VideoEncoder({
        output: (chunk) => { const data = new Uint8Array(chunk.byteLength); chunk.copyTo(data); self.muxer.add(data, Math.round(chunk.timestamp / 1000), chunk.type === "key"); },
        error: (e) => { self.failure = e; },
      });
      self.encoder.configure(config);
      return self;
    }
    return null;
  }

  async addFrame(canvas: HTMLCanvasElement) {
    if (this.failure) throw this.failure;
    // Keep the encoder's queue short: frames hold full-size bitmaps.
    while (this.encoder.encodeQueueSize > 4) await new Promise(r => setTimeout(r, 5));
    const timestamp = Math.round((this.count * 1e6) / this.fps);
    const frame = new VideoFrame(canvas, { timestamp, duration: Math.round(1e6 / this.fps) });
    this.encoder.encode(frame, { keyFrame: this.count % Math.max(1, Math.round(this.fps)) === 0 });
    frame.close();
    this.count++;
  }

  async finish(): Promise<Uint8Array> {
    await this.encoder.flush();
    if (this.failure) throw this.failure;
    this.encoder.close();
    return this.muxer.finish(Math.round(1000 / this.fps));
  }

  close() { try { this.encoder.close(); } catch { /* already closed */ } }
}
