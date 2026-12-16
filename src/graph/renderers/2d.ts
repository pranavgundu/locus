import type {
  LineLayer,
  FillLayer,
  PointLayer,
  PeriodicLayer,
  ImplicitLayer,
  Layer,
  Transform,
} from "../types";
import {
  PERIODIC_VS,
  PERIODIC_FS,
  LINE_VS,
  LINE_FS,
  FILL_VS,
  FILL_FS,
  POINT_VS,
  POINT_FS, POINT_SHAPE_CODES } from "../shaders/2d";
import { ExpressionShaderCache } from "../shaders";
import type { Pt } from "../../lib/types";
import type { RGB } from "../colors";
import type { Bounds } from "../../engine/viewport";
import { prepareStrokes } from "../strokes";
import { covers, reprojection, type ViewFrame } from "../reproject";
import { freshShadow, pickPooled, poolCapacity, shadowUpdate, stepScale } from "./state";

/**
 * WebGL2 renderer for sampled 2D geometry.
 *
 * Geometry is uploaded once per engine result, relative to an origin near the
 * sampled window so float32 keeps full precision at large translations. Pan
 * and zoom only change uniforms, which is what keeps interaction at 60 fps
 * while the engine resamples in a worker.
 *
 * Curves are instanced capsules: each segment expands to a quad and the
 * fragment shader measures distance to the segment, which gives round joins,
 * round caps, and analytic anti-aliasing without tessellating joins.
 */

type Gpu = {
  id: string;
  vao: WebGLVertexArrayObject;
  buf: WebGLBuffer;
  /** Buffer capacity in float32 elements. */
  cap: number;
  count: number;
};
type Slot = { vao: WebGLVertexArrayObject; buf: WebGLBuffer; cap: number };
/** Spare buffer/VAO pairs kept for reuse; the rest are deleted. */
const POOL_LIMIT = 48;
type Target = { fbo: WebGLFramebuffer; tex: WebGLTexture; w: number; h: number };
/** Identity of a shader instance: equal objects draw the same picture for a given view. */
const shaderKeys = new WeakMap<object, number>();
let shaderSequence = 0;
function dashPattern(dash: string | undefined, width: number): [number, number] {
  return dash === "dashed" ? [width * 3, width * 2.2] : dash === "dotted" ? [0.001, width * 2.2] : [0, 0];
}

function shaderKey(shader: object) {
  let key = shaderKeys.get(shader);
  if (key === undefined) shaderKeys.set(shader, (key = ++shaderSequence));
  return key;
}
type Batch = Gpu &
  (
    | { kind: "line"; layer: LineLayer }
    | { kind: "fill"; layer: FillLayer }
    | { kind: "point"; layer: PointLayer }
    | { kind: "periodic"; layer: PeriodicLayer }
    | { kind: "implicit"; layer: ImplicitLayer }
  );

/** Phase is reduced in double precision before sending it to the GPU. */
export function periodicPattern(layer: PeriodicLayer, t: Transform) {
  const center = layer.axis === "x" ? t.cx : t.cy;
  const scale = (layer.axis === "x" ? t.sx : t.sy) * t.dpr;
  const period = layer.spacing * scale;
  const phase =
    (((center % layer.spacing) - (layer.offset % layer.spacing)) %
      layer.spacing) *
    scale;
  return { period: Math.max(1e-6, period), phase };
}


function compile(gl: WebGL2RenderingContext, vs: string, fs: string) {
  const program = gl.createProgram()!;
  for (const [type, src] of [
    [gl.VERTEX_SHADER, vs],
    [gl.FRAGMENT_SHADER, fs],
  ] as const) {
    const shader = gl.createShader(type)!;
    gl.shaderSource(shader, src);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS))
      throw new Error(gl.getShaderInfoLog(shader) ?? "shader");
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS))
    throw new Error(gl.getProgramInfoLog(program) ?? "link");
  const uniforms: Record<string, WebGLUniformLocation | null> = {};
  const n = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS) as number;
  for (let i = 0; i < n; i++) {
    const name = gl.getActiveUniform(program, i)!.name;
    uniforms[name] = gl.getUniformLocation(program, name);
  }
  return { program, u: uniforms };
}

const COMPOSITE_FS = `#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec2 u_res;
out vec4 o;
void main() { o = texture(u_tex, gl_FragCoord.xy / u_res); }`;

/** Draws the stored previous frame, sampled at `src = frag * u_k + u_b` (device px, y down). */
const REPROJECT_FS = `#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec2 u_res, u_k, u_b;
out vec4 o;
void main() {
  vec2 p = vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y) * u_k + u_b;
  vec2 uv = vec2(p.x / u_res.x, 1.0 - p.y / u_res.y);
  if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) discard;
  o = texture(u_tex, uv);
}`;

/** The view counts as moving until it has been still this long (ms). */
const STILL_MS = 150;

export class Renderer2D {
  private gl: WebGL2RenderingContext;
  private line;
  private fill;
  private point;
  private periodic;
  private expressionShaders: ExpressionShaderCache;
  private batches: Batch[] = [];
  private origin = { x: 0, y: 0 };
  /** Pixels per unit (x) the dash arc lengths were measured at. */
  private arcAt = 1;
  private arcAtY = 1;
  readonly softwareRendering: boolean;
  hidden = new Set<string>();
  background: RGB = [1, 1, 1];

  // ---- frame pacing ----
  // At most one frame of GPU work in flight. When a frame costs more than a
  // display interval, queued frames would otherwise pile up and input lag grows
  // for the whole gesture; instead the next paint waits and draws the newest view.
  private fence: WebGLSync | null = null;
  private fenceAt = 0;
  private fenceScale = 1;
  /** Share of the frame's rows refined at full resolution in the fenced frame. */
  private fenceBand = 0;
  /** Share of rows refined per frame while still, fitted to the frame budget. */
  private band = 1;
  /** The fence was seen unfinished, so its completion time is a real measurement. */
  private fenceWaited = false;
  private interval = 1000 / 60;
  private lastFrameAt = 0;

  // ---- dynamic resolution ----
  // Per-pixel layers (implicit curves) cost GPU time proportional to pixels.
  // While the view moves they are drawn into a smaller buffer sized to fit the
  // frame budget, then once at full resolution when it is still.
  private scale = 0;
  private goodFrames = 0;
  private movedAt = -Infinity;
  private lastView = "";
  private stillTimer = 0;
  private composite;
  private reproject;
  // ---- reprojection of the last fully covered frame (see ../reproject.ts) ----
  // One screen-size texture, reallocated only when the canvas size changes. It is filled by a
  // GPU copy of the canvas after a draw that was exact, and only ever shown in the blank strips
  // outside the uploaded geometry while a new scene is pending.
  private snap: { tex: WebGLTexture; w: number; h: number; view: ViewFrame | null; key: string } | null = null;
  private uploadedBounds: Bounds | null = null;
  private layersEpoch = 0;
  private targets: Partial<Record<"preview" | "full", Target>> = {};
  /** Full-resolution per-pixel layers, kept between paints; `rows` from the top are final. */
  private accumulated: { content: string; rows: number; preview: { w: number; h: number } | null } = { content: "", rows: 0, preview: null };

  constructor(
    readonly canvas: HTMLCanvasElement,
    onShaderError: (error: Error) => void = console.error,
    onShaderPending: () => void = () => {},
  ) {
    // The canvas is cleared to transparent and the page's paper shows through it. Blending
    // with SRC_ALPHA / ONE_MINUS_SRC_ALPHA (alpha: ONE / ONE_MINUS_SRC_ALPHA) leaves
    // premultiplied colour in the buffer, so the canvas must say so. Otherwise the browser
    // multiplies by alpha a second time, and translucent fills turn grey on light paper and
    // vanish on dark paper.
    const gl = canvas.getContext("webgl2", {
      antialias: false,
      premultipliedAlpha: true,
    });
    if (!gl) throw new Error("WebGL2 is not available");
    const info = gl.getExtension("WEBGL_debug_renderer_info");
    const renderer = info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : "";
    this.softwareRendering = /swiftshader|llvmpipe|softpipe|software rasterizer/i.test(String(renderer));

    this.gl = gl;
    this.line = compile(gl, LINE_VS, LINE_FS);
    this.fill = compile(gl, FILL_VS, FILL_FS);
    this.point = compile(gl, POINT_VS, POINT_FS);
    this.periodic = compile(gl, PERIODIC_VS, PERIODIC_FS);
    this.composite = compile(gl, PERIODIC_VS, COMPOSITE_FS);
    this.reproject = compile(gl, PERIODIC_VS, REPROJECT_FS);
    this.onSettle = onShaderPending;
    this.expressionShaders = new ExpressionShaderCache(
      gl,
      onShaderError,
      onShaderPending,
    );
  }

  /** Replace all geometry. `origin` should be the centre of the sampled window; `ppu` the current px/unit. */
  setLayers(
    layers: Layer[],
    origin: Pt,
    ppu: number,
    viewport?: { bounds: Bounds; sy: number },
  ) {
    const gl = this.gl;
    // Buffers hold coordinates relative to the origin, and strokes prepared for
    // this window and scale. While those stay the same, a layer object seen
    // before (build2D reuses unchanged rows' layers) keeps its uploaded buffer.
    const upload = `${origin.x},${origin.y},${ppu},${viewport ? `${viewport.bounds.x_min},${viewport.bounds.x_max},${viewport.bounds.y_min},${viewport.bounds.y_max},${viewport.sy}` : ""}`;
    const previous = new Map<object, Batch>();
    if (upload === this.uploadKey) for (const b of this.batches) previous.set(b.layer, b);
    const kept = new Set<Batch>();
    this.uploadKey = upload;
    this.uploadedBounds = viewport ? viewport.bounds : null;
    this.layersEpoch++;
    const old = this.batches;
    this.batches = [];
    this.expressionShaders.retain(
      layers.flatMap((l) => (l.kind === "implicit" ? [l] : [])),
    );
    this.origin = origin;
    this.arcAt = ppu;
    this.arcAtY = viewport?.sy || ppu;
    const ox = origin.x,
      oy = origin.y,
      arcSy = this.arcAtY;
    for (const layer of layers) {
      const reuse = previous.get(layer);
      if (reuse && !kept.has(reuse)) {
        kept.add(reuse);
        this.batches.push(reuse);
        continue;
      }
      let slot: Slot | null = null;
      if (layer.kind === "line") {
        const paths = viewport
          ? prepareStrokes(
              layer.paths,
              viewport.bounds,
              ppu,
              viewport.sy,
              layer.dash === "solid" ? 0.15 : 0,
              Math.max(16, layer.width),
            )
          : layer.paths;
        let n = 0;
        for (const p of paths) n += Math.max(0, p.length - 1);
        const colored = !!layer.colored, stride = colored ? 11 : 5;
        const data = this.scratchOf(n * stride);
        let k = 0;
        for (const path of paths) {
          let arc = 0;
          for (let i = 1; i < path.length; i++) {
            const a = path[i - 1],
              b = path[i];
            if (!Number.isFinite(a.x + a.y + b.x + b.y)) {
              arc = 0;
              continue;
            }
            data[k++] = a.x - ox;
            data[k++] = a.y - oy;
            data[k++] = b.x - ox;
            data[k++] = b.y - oy;
            data[k++] = arc;
            if (colored) for (const c of [a.c ?? layer.color, b.c ?? layer.color]) data.set(c, (k += 3) - 3);
            arc += Math.hypot((b.x - a.x) * ppu, (b.y - a.y) * arcSy);
          }
        }
        slot = this.upload(data.subarray(0, k));
        gl.enableVertexAttribArray(0);
        gl.vertexAttribPointer(0, 4, gl.FLOAT, false, stride * 4, 0);
        gl.vertexAttribDivisor(0, 1);
        gl.enableVertexAttribArray(1);
        gl.vertexAttribPointer(1, 1, gl.FLOAT, false, stride * 4, 16);
        gl.vertexAttribDivisor(1, 1);
        if (colored)
          for (const [loc, at] of [[2, 20], [3, 32]]) {
            gl.enableVertexAttribArray(loc);
            gl.vertexAttribPointer(loc, 3, gl.FLOAT, false, stride * 4, at);
            gl.vertexAttribDivisor(loc, 1);
          }
        this.batches.push({
          id: layer.id,
          kind: "line",
          vao: slot!.vao,
          buf: slot!.buf,
          cap: slot!.cap,
          count: k / stride,
          layer,
        });
      } else if (layer.kind === "fill") {
        const data = this.scratchOf(layer.triangles.length).subarray(0, layer.triangles.length);
        for (let i = 0; i < data.length; i += 2) {
          data[i] = layer.triangles[i] - ox;
          data[i + 1] = layer.triangles[i + 1] - oy;
        }
        slot = this.upload(data);
        gl.enableVertexAttribArray(0);
        gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 8, 0);
        this.batches.push({
          id: layer.id,
          kind: "fill",
          vao: slot!.vao,
          buf: slot!.buf,
          cap: slot!.cap,
          count: data.length / 2,
          layer,
        });
      } else if (layer.kind === "periodic") {
        slot = this.upload(this.scratchOf(0).subarray(0, 0));
        this.batches.push({
          id: layer.id,
          kind: "periodic",
          vao: slot!.vao,
          buf: slot!.buf,
          cap: slot!.cap,
          count: 4,
          layer,
        });
      } else if (layer.kind === "implicit") {
        slot = this.upload(this.scratchOf(0).subarray(0, 0));
        this.batches.push({
          id: layer.id,
          kind: "implicit",
          vao: slot!.vao,
          buf: slot!.buf,
          cap: slot!.cap,
          count: 4,
          layer,
        });
      } else {
        const colored = !!layer.colored, stride = colored ? 5 : 2;
        const data = this.scratchOf(layer.points.length * stride).subarray(0, layer.points.length * stride);
        layer.points.forEach((p, i) => {
          data[i * stride] = p.x - ox;
          data[i * stride + 1] = p.y - oy;
          if (colored) data.set(p.c ?? layer.color, i * stride + 2);
        });
        slot = this.upload(data);
        gl.enableVertexAttribArray(0);
        gl.vertexAttribPointer(0, 2, gl.FLOAT, false, stride * 4, 0);
        gl.vertexAttribDivisor(0, 1);
        if (colored) {
          gl.enableVertexAttribArray(1);
          gl.vertexAttribPointer(1, 3, gl.FLOAT, false, stride * 4, 8);
          gl.vertexAttribDivisor(1, 1);
        }
        this.batches.push({
          id: layer.id,
          kind: "point",
          vao: slot!.vao,
          buf: slot!.buf,
          cap: slot!.cap,
          count: layer.points.length,
          layer,
        });
      }
    }
    gl.bindVertexArray(null);
    for (const b of old) {
      if (kept.has(b)) continue;
      if (this.pool.length < POOL_LIMIT) this.pool.push({ vao: b.vao, buf: b.buf, cap: b.cap });
      else {
        gl.deleteBuffer(b.buf);
        gl.deleteVertexArray(b.vao);
      }
    }
  }
  private uploadKey = "";
  private pool: Slot[] = [];
  private scratch = new Float32Array(1024);

  /** One scratch array reused across layers; grows geometrically. */
  private scratchOf(n: number) {
    if (this.scratch.length < n) this.scratch = new Float32Array(poolCapacity(n));
    return this.scratch;
  }

  /**
   * Take a pooled buffer/VAO pair (or make one), leave it bound with clean attribute state,
   * and fill it with `data`. Reused buffers are orphaned then written with bufferSubData;
   * the VAO's attribute arrays are all disabled because the previous layer may have used more.
   */
  private upload(data: Float32Array): Slot {
    const gl = this.gl;
    const i = pickPooled(this.pool.map((p) => p.cap), data.length);
    let slot: Slot;
    if (i >= 0) slot = this.pool.splice(i, 1)[0];
    else slot = { vao: gl.createVertexArray()!, buf: gl.createBuffer()!, cap: 0 };
    gl.bindVertexArray(slot.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, slot.buf);
    for (let loc = 0; loc < 4; loc++) {
      gl.disableVertexAttribArray(loc);
      gl.vertexAttribDivisor(loc, 0);
    }
    if (!slot.cap || data.length > slot.cap) slot.cap = poolCapacity(data.length);
    gl.bufferData(gl.ARRAY_BUFFER, slot.cap * 4, gl.DYNAMIC_DRAW);
    if (data.length) gl.bufferSubData(gl.ARRAY_BUFFER, 0, data);
    return slot;
  }

  private onSettle: () => void;

  /**
   * False while the GPU is still busy with the previous frame: the caller should
   * skip this paint and try again next frame, so the newest view is drawn once
   * the GPU is free instead of queueing behind stale frames.
   */
  ready(now = performance.now()): boolean {
    const gl = this.gl;
    if (!this.fence) return true;
    if (gl.clientWaitSync(this.fence, 0, 0) === gl.TIMEOUT_EXPIRED) {
      this.fenceWaited = true;
      return false;
    }
    gl.deleteSync(this.fence);
    this.fence = null;
    // Finished before anyone looked: it took at most the time since it was submitted,
    // and nothing more is known (the next paint may come seconds later).
    const elapsed = this.fenceWaited ? now - this.fenceAt : Math.min(now - this.fenceAt, this.interval);
    this.observe(elapsed, this.fenceScale);
    if (this.fenceBand) {
      // Cost scales with rows: shrink straight to a band that fits the frame, and
      // grow quickly while bands finish within it.
      if (elapsed > this.interval * 1.5) this.band = Math.max(1 / 32, this.fenceBand * (this.interval / elapsed));
      else this.band = Math.min(1, Math.max(this.band, this.fenceBand) * 2);
    }
    return true;
  }

  /** Fit the moving-view resolution to the observed frame cost (quantized to frames by fences). */
  private observe(elapsed: number, used: number) {
    if (!this.scale || !used) return;
    const next = stepScale(this.scale, used, elapsed, this.interval, this.goodFrames);
    this.scale = next.scale;
    this.goodFrames = next.goodFrames;
  }

  /** Asks for another paint to continue band refinement. */
  private refine() {
    // The paint scheduler draws the next band on the next frame.
    queueMicrotask(() => this.onSettle());
  }

  private freeTargets() {
    const gl = this.gl;
    for (const slot of ["preview", "full"] as const) {
      const target = this.targets[slot];
      if (!target) continue;
      gl.deleteFramebuffer(target.fbo);
      gl.deleteTexture(target.tex);
      delete this.targets[slot];
    }
    this.accumulated = { content: "", rows: 0, preview: null };
  }

  private offscreen(slot: "preview" | "full", w: number, h: number): Target {
    const gl = this.gl;
    const current = this.targets[slot];
    if (current && current.w === w && current.h === h) return current;
    if (current) {
      gl.deleteFramebuffer(current.fbo);
      gl.deleteTexture(current.tex);
      if (slot === "full") this.accumulated.content = "";
    }
    const tex = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    const fbo = gl.createFramebuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    return (this.targets[slot] = { fbo, tex, w, h });
  }

  /** Returns false when the frame is provisional (a shader still compiling, or reduced resolution). */
  /** Last uniform values written in the draw loop, keyed by location. */
  private uniformCache = new Map<WebGLUniformLocation, Float32Array>();

  /** Forget the stored previous frame, so nothing from it can be drawn again. */
  invalidateReprojection() {
    if (this.snap) this.snap.view = null;
  }

  /** `pending`: a newer scene is still being sampled, so the uploaded geometry is stale. */
  draw(t: Transform, pending = false): boolean {
    let complete = true;
    const gl = this.gl,
      { dpr } = t;
    const now = performance.now();
    if (this.lastFrameAt && now - this.lastFrameAt < 50)
      this.interval = this.interval * 0.9 + Math.max(4, now - this.lastFrameAt) * 0.1;
    this.lastFrameAt = now;
    const w = Math.max(1, Math.round(t.width * dpr)),
      h = Math.max(1, Math.round(t.height * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    const view = `${t.cx},${t.cy},${t.sx},${t.sy},${w},${h}`;
    if (view !== this.lastView) { this.lastView = view; this.movedAt = now; }
    const moving = now - this.movedAt < STILL_MS;
    const perPixel = this.batches.some((b) => b.kind === "implicit" && !this.hidden.has(b.id));
    if (perPixel && !this.scale) this.scale = 1;
    const detail = moving && perPixel ? this.scale : 1;
    if (detail < 1) {
      complete = false;
      // Redraw at full resolution once the view has been still long enough.
      clearTimeout(this.stillTimer);
      this.stillTimer = window.setTimeout(() => this.onSettle(), STILL_MS + 10);
    }
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFuncSeparate(
      gl.SRC_ALPHA,
      gl.ONE_MINUS_SRC_ALPHA,
      gl.ONE,
      gl.ONE_MINUS_SRC_ALPHA,
    );
    // Blank strips outside the uploaded geometry show the previous frame, moved to this view.
    // Per-pixel and full-screen periodic layers are exact everywhere, so those documents skip it.
    const exactEverywhere = this.batches.some((b) => (b.kind === "implicit" || b.kind === "periodic") && !this.hidden.has(b.id));
    // Per-pixel render targets and the reprojection texture are only useful while something needs them.
    if (!this.batches.some((b) => b.kind === "implicit" && !this.hidden.has(b.id))) this.freeTargets();
    if (exactEverywhere && this.snap) {
      gl.deleteTexture(this.snap.tex);
      this.snap = null;
    }
    const frame: ViewFrame = { cx: t.cx, cy: t.cy, sx: t.sx, sy: t.sy, width: t.width, height: t.height, dpr };
    const snap = this.snap;
    const plan = !exactEverywhere && snap && snap.view && snap.w === w && snap.h === h
      ? reprojection(snap.view, frame, this.uploadedBounds, pending)
      : null;
    if (plan && plan.needed && snap) {
      gl.useProgram(this.reproject.program);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, snap.tex);
      gl.uniform1i(this.reproject.u.u_tex, 0);
      gl.uniform2f(this.reproject.u.u_res, w, h);
      gl.uniform2f(this.reproject.u.u_k, plan.scale.x, plan.scale.y);
      gl.uniform2f(this.reproject.u.u_b, plan.offset.x * dpr, plan.offset.y * dpr);
      gl.blendFuncSeparate(gl.ONE, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.enable(gl.SCISSOR_TEST);
      for (const g of plan.gaps) {
        const x0 = Math.max(0, Math.floor(g.x0 * dpr)), x1 = Math.min(w, Math.ceil(g.x1 * dpr));
        const y0 = Math.max(0, Math.floor(g.y0 * dpr)), y1 = Math.min(h, Math.ceil(g.y1 * dpr));
        if (x1 <= x0 || y1 <= y0) continue;
        gl.scissor(x0, h - y1, x1 - x0, y1 - y0);
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      }
      gl.disable(gl.SCISSOR_TEST);
      gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      // Interim: the next paint (and the settled one) must draw exactly.
      complete = false;
    }
    const reprojected = !!plan && plan.needed;
    const scale = [t.sx * dpr, t.sy * dpr],
      offset = [this.origin.x - t.cx, this.origin.y - t.cy],
      res = [w, h];
    const common = (u: Record<string, WebGLUniformLocation | null>) => {
      gl.uniform2fv(u.u_scale, scale);
      gl.uniform2fv(u.u_offset, offset);
      gl.uniform2fv(u.u_res, res);
    };
    // Fills under curves under points, each in document order.
    const implicit: { b: Extract<Batch, { kind: "implicit" }>; shader: NonNullable<ReturnType<ExpressionShaderCache["get"]>> }[] = [];
    const waiting = new Set<string>();
    for (const b of this.batches) {
      if (b.kind !== "implicit" || this.hidden.has(b.id)) continue;
      const shader = this.expressionShaders.get(b.layer);
      if (shader) implicit.push({ b, shader });
      else {
        waiting.add(b.id);
        if (this.expressionShaders.pending(b.layer)) complete = false;
      }
    }
    // A graph's CPU preview stays until every one of its shader passes (fill and
    // each boundary) can be drawn.
    const readyImplicit = new Set(implicit.flatMap(({ b }) => (waiting.has(b.id) ? [] : [b.id])));
    /** Draws the ready per-pixel layers into the bound framebuffer at `detail` resolution. */
    const drawImplicit = (detail: number, fw: number, fh: number) => {
      const implicitScale = [detail * t.sx * dpr, detail * t.sy * dpr], implicitRes = [fw, fh];
      // Document order is kept (blending), so only consecutive layers sharing a program
      // skip the program switch and the per-frame view uniforms.
      let bound: unknown = null;
      for (const { b, shader } of implicit) {
        if (bound !== shader.program) {
          bound = shader.program;
          gl.useProgram(shader.program);
          gl.uniform2fv(shader.u.u_scale, implicitScale);
          gl.uniform2fv(shader.u.u_offset, offset);
          gl.uniform2fv(shader.u.u_res, implicitRes);
          gl.uniform3f(shader.u.ls_center, t.cx, t.cy, 0);
          gl.uniform2f(shader.u.u_center, t.cx, t.cy);
        }
        gl.bindVertexArray(b.vao);
        gl.uniform4f(shader.u.u_color, b.layer.color[0], b.layer.color[1], b.layer.color[2], b.layer.alpha);
        if (shader.constants.length) gl.uniform4fv(shader.u.ls_constants, shader.constants);
        if (shader.maskConstants.length) gl.uniform4fv(shader.u.m_ls_constants, shader.maskConstants);
        if (b.layer.shader.phases.length)
          gl.uniform4fv(shader.u.ls_phases, shader.anchors.update([t.cx, t.cy, 0]));
        gl.uniform1f(shader.u.u_width, Math.max(1, b.layer.width * dpr * detail));
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      }
    };
    const into = (target: Target, fw: number, fh: number, clear: boolean) => {
      gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
      gl.viewport(0, 0, fw, fh);
      if (clear) gl.clear(gl.COLOR_BUFFER_BIT);
    };
    /** Composites a premultiplied target "over" the canvas, within rows [y0, y1) when given. */
    const composite = (target: Target, y0 = 0, y1 = h) => {
      if (y1 <= y0) return;
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.viewport(0, 0, w, h);
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(0, y0, w, y1 - y0);
      gl.useProgram(this.composite.program);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, target.tex);
      gl.uniform1i(this.composite.u.u_tex, 0);
      gl.uniform2fv(this.composite.u.u_res, res);
      gl.blendFuncSeparate(gl.ONE, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.disable(gl.SCISSOR_TEST);
    };
    let used = 0, band = 0;
    for (const pass of ["fill", "line", "periodic", "point"] as const) {
      if (pass === "line" && implicit.length) {
        if (detail < 1) {
          // Moving: the whole picture at a resolution that fits the frame budget.
          const fw = Math.max(1, Math.round(w * detail)), fh = Math.max(1, Math.round(h * detail));
          const target = this.offscreen("preview", fw, fh);
          into(target, fw, fh, true);
          drawImplicit(detail, fw, fh);
          composite(target);
          used = detail;
          this.accumulated.content = "";
        } else {
          // Still: render at full resolution once, keep it, and redraw it from the
          // texture. When a full frame of these shaders costs more than the frame
          // budget, show a reduced preview at once and refine in bands of rows that
          // each fit the budget, so no single GPU frame blocks input or the page.
          const acc = this.accumulated;
          const content = `${view}|${implicit.map(({ b }) => `${b.id}:${b.layer.pass ?? "stroke"}:${b.layer.polar ? 1 : 0}:${shaderKey(b.layer.shader)}:${b.layer.mask ? shaderKey(b.layer.mask) : 0}:${b.layer.color}:${b.layer.alpha}:${b.layer.width}`).join(";")}`;
          const full = this.offscreen("full", w, h);
          if (acc.content !== content) {
            acc.content = content;
            acc.rows = 0;
            acc.preview = null;
            into(full, w, h, true);
          }
          if (acc.rows < h) {
            if (this.band < 1 && !acc.preview && acc.rows === 0 && this.scale < 1) {
              // Several frames to go: show the whole picture at reduced resolution first.
              const pw = Math.max(1, Math.round(w * this.scale)), ph = Math.max(1, Math.round(h * this.scale));
              const target = this.offscreen("preview", pw, ph);
              into(target, pw, ph, true);
              drawImplicit(this.scale, pw, ph);
              acc.preview = { w: pw, h: ph };
              used = this.scale;
            } else {
              const rows = Math.min(h - acc.rows, Math.max(16, Math.ceil(h * this.band)));
              into(full, w, h, false);
              gl.enable(gl.SCISSOR_TEST);
              // Top rows first (GL rows count from the bottom).
              gl.scissor(0, h - acc.rows - rows, w, rows);
              drawImplicit(1, w, h);
              gl.disable(gl.SCISSOR_TEST);
              acc.rows += rows;
              band = rows / h;
              // A whole frame also measures the cost the moving preview must fit.
              if (rows === h) used = 1;
            }
          }
          if (acc.rows < h) {
            complete = false;
            if (acc.preview) composite(this.offscreen("preview", acc.preview.w, acc.preview.h), 0, h - acc.rows);
            this.refine();
          }
          composite(full, h - acc.rows, h);
        }
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        gl.viewport(0, 0, w, h);
      }
      const prog = this[pass];
      gl.useProgram(prog.program);
      common(prog.u);
      // Last value set per uniform location: batches of one style skip the redundant GL calls.
      const last = this.uniformCache;
      const shadowOf = (loc: WebGLUniformLocation, n: number) => {
        let sh = last.get(loc);
        if (!sh) last.set(loc, (sh = freshShadow(n)));
        return sh;
      };
      const set1 = (loc: WebGLUniformLocation | null, v: number) => {
        if (loc && shadowUpdate(shadowOf(loc, 1), v)) gl.uniform1f(loc, v);
      };
      const set2 = (loc: WebGLUniformLocation | null, x: number, y: number) => {
        if (loc && shadowUpdate(shadowOf(loc, 2), x, y)) gl.uniform2f(loc, x, y);
      };
      const set4 = (loc: WebGLUniformLocation | null, x: number, y: number, z: number, w: number) => {
        if (loc && shadowUpdate(shadowOf(loc, 4), x, y, z, w)) gl.uniform4f(loc, x, y, z, w);
      };
      for (const b of this.batches) {
        if (b.kind !== pass || !b.count || this.hidden.has(b.id)) continue;
        gl.bindVertexArray(b.vao);
        if (b.kind === "fill") {
          if (b.layer.fallbackFor && readyImplicit.has(b.layer.fallbackFor)) continue;
          set4(prog.u.u_color, b.layer.color[0], b.layer.color[1], b.layer.color[2], b.layer.alpha);
          gl.drawArrays(gl.TRIANGLES, 0, b.count);
        } else if (b.kind === "line") {
          if (b.layer.fallbackFor && readyImplicit.has(b.layer.fallbackFor))
            continue;
          const width = b.layer.width * dpr;
          set4(prog.u.u_color, b.layer.color[0], b.layer.color[1], b.layer.color[2], b.layer.alpha);
          set1(prog.u.u_width, width);
          set1(prog.u.u_vary, b.layer.colored ? 1 : 0);
          set1(prog.u.u_half, width * 0.5 + 1);
          set1(prog.u.u_arcScale, (Math.sqrt((t.sx * t.sy) / (this.arcAt * this.arcAtY))) * dpr);
          { const d = dashPattern(b.layer.dash, width); set2(prog.u.u_dash, d[0], d[1]); }
          gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, b.count);
        } else if (b.kind === "periodic") {
          const pattern = periodicPattern(b.layer, t),
            width = b.layer.width * dpr;
          set4(prog.u.u_color, b.layer.color[0], b.layer.color[1], b.layer.color[2], b.layer.alpha);
          set1(prog.u.u_axis, b.layer.axis === "x" ? 0 : 1);
          set1(prog.u.u_period, pattern.period);
          set1(prog.u.u_phase, pattern.phase);
          set1(prog.u.u_width, width);
          { const d = dashPattern(b.layer.dash, width); set2(prog.u.u_dash, d[0], d[1]); }
          gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
        } else {
          set4(prog.u.u_color, b.layer.color[0], b.layer.color[1], b.layer.color[2], b.layer.alpha);
          set4(prog.u.u_fill, this.background[0], this.background[1], this.background[2], 1);
          const shape = POINT_SHAPE_CODES[b.layer.shape ?? (b.layer.open ? "open" : "point")];
          const outline = b.layer.outline ? 2 * dpr : 0;
          set1(prog.u.u_size, b.layer.size * dpr);
          // Stars and triangles reach past the radius; the outline adds a halo around them.
          set1(prog.u.u_extent, b.layer.size * dpr * 1.4 + outline + 1);
          if (prog.u.u_shape && shadowUpdate(shadowOf(prog.u.u_shape, 1), shape)) gl.uniform1i(prog.u.u_shape, shape);
          set1(prog.u.u_outline, outline);
          set1(prog.u.u_ring, shape === 1 ? 2 * dpr : 0);
          set1(prog.u.u_vary, b.layer.colored ? 1 : 0);
          gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, b.count);
        }
      }
    }
    gl.bindVertexArray(null);
    // Keep this frame for later when it is exact: nothing reprojected in it, nothing provisional,
    // and the uploaded geometry covers the whole view. A frame that does not qualify leaves the
    // stored one alone; one that does replaces it, which drops any older picture at once.
    if (!reprojected && complete && !exactEverywhere && covers(frame, this.uploadedBounds)) {
      const key = `${view}|${this.layersEpoch}|${[...this.hidden].join(",")}`;
      if (!this.snap || this.snap.w !== w || this.snap.h !== h) {
        if (this.snap) gl.deleteTexture(this.snap.tex);
        const tex = gl.createTexture()!;
        gl.bindTexture(gl.TEXTURE_2D, tex);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        this.snap = { tex, w, h, view: null, key: "" };
      }
      if (this.snap.key !== key || !this.snap.view) {
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        gl.bindTexture(gl.TEXTURE_2D, this.snap.tex);
        gl.copyTexSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 0, 0, w, h);
        this.snap.key = key;
        this.snap.view = frame;
      }
    }
    if (this.fence) gl.deleteSync(this.fence);
    this.fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
    this.fenceAt = now;
    this.fenceScale = used;
    this.fenceBand = band;
    this.fenceWaited = false;
    gl.flush();
    return complete;
  }

  dispose() {
    const gl = this.gl;
    for (const b of this.batches) {
      gl.deleteBuffer(b.buf);
      gl.deleteVertexArray(b.vao);
    }
    this.batches = [];
    for (const p of this.pool) {
      gl.deleteBuffer(p.buf);
      gl.deleteVertexArray(p.vao);
    }
    this.pool = [];
    this.expressionShaders.dispose();
    clearTimeout(this.stillTimer);
    if (this.fence) gl.deleteSync(this.fence);
    for (const target of Object.values(this.targets)) {
      gl.deleteFramebuffer(target.fbo);
      gl.deleteTexture(target.tex);
    }
    gl.deleteProgram(this.composite.program);
    gl.deleteProgram(this.reproject.program);
    if (this.snap) gl.deleteTexture(this.snap.tex);
    this.snap = null;
    for (const p of [this.line, this.fill, this.point, this.periodic])
      gl.deleteProgram(p.program);
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
