import { gridValues } from "../ticks";
import { SURF_VS, SURF_FS, LINE_VS, LINE_FS, PT_VS, PT_FS, PROBE_VS, PROBE_FS } from "../shaders/3d";
import type { Pt3 } from "../../lib/types";
import type { RGB } from "../colors";
import { clipSegment3D } from "../clip";
import { POINT_SHAPE_CODES } from "../shaders/2d";
import type { PointShape } from "../../state/model";
import type { SurfaceMesh } from "../../engine/mesh";
import { weldMesh } from "../weld";
import { renderScale } from "../scale";

export { renderScale, pixelRatio } from "../scale";

/** Column-major 4×4 helpers; only what an orbit camera needs. */
type M4 = Float32Array;
/** `out = a * b`; `out` must not alias an input. */
const mul = (out: M4, a: M4, b: M4): M4 => {
  for (let i = 0; i < 4; i++)
    for (let j = 0; j < 4; j++) {
      let s = 0;
      for (let k = 0; k < 4; k++) s += a[k * 4 + j] * b[i * 4 + k];
      out[i * 4 + j] = s;
    }
  return out;
};
const perspective = (out: M4, fovy: number, aspect: number, near: number, far: number): M4 => {
  const f = 1 / Math.tan(fovy / 2), nf = 1 / (near - far);
  out.fill(0);
  out[0] = f / aspect; out[5] = f; out[10] = (far + near) * nf; out[11] = -1; out[14] = 2 * far * near * nf;
  return out;
};
/** Parallel projection showing `top` units above and below the centre of the view. */
const orthographic = (out: M4, top: number, aspect: number, near: number, far: number): M4 => {
  const nf = 1 / (near - far);
  out.fill(0);
  out[0] = 1 / (top * aspect); out[5] = 1 / top; out[10] = 2 * nf; out[14] = (far + near) * nf; out[15] = 1;
  return out;
};
/** Camera looking at the origin from `eye`; world z is up. */
const lookAtOrigin = (out: M4, ex: number, ey: number, ez: number): M4 => {
  const dist = Math.hypot(ex, ey, ez);
  const fx = -ex / dist, fy = -ey / dist, fz = -ez / dist;
  // s = f × up, up = (0, 0, 1)
  let sx = fy, sy = -fx, sz = 0;
  const sl = Math.hypot(sx, sy, sz) || 1;
  sx /= sl; sy /= sl; sz /= sl;
  const ux = sy * fz - sz * fy, uy = sz * fx - sx * fz, uz = sx * fy - sy * fx;
  out[0] = sx; out[1] = ux; out[2] = -fx; out[3] = 0;
  out[4] = sy; out[5] = uy; out[6] = -fy; out[7] = 0;
  out[8] = sz; out[9] = uz; out[10] = -fz; out[11] = 0;
  out[12] = -(sx * ex + sy * ey + sz * ez); out[13] = -(ux * ex + uy * ey + uz * ez); out[14] = fx * ex + fy * ey + fz * ez; out[15] = 1;
  return out;
};

/** Vertical field of view at full perspective. The default setting (0.5) gives 0.6 rad:
 * narrow enough that the cube keeps its shape, wide enough to read as 3D. */
const MAX_FOV = 1.2;
/** The field of view for a perspective setting from 0 (orthographic) to 1. */
export const fieldOfView = (perspective: number) => Math.max(0, Math.min(1, perspective)) * MAX_FOV;
/** What must stay in frame at every orientation, in cube half-widths: the cube's
 * bounding sphere (√3) plus room for the axis names just past the faces. Fitting
 * a sphere rather than the projected cube keeps the box the same size while it
 * turns, instead of breathing in and out as corners swing toward the camera. */
const FRAME_RADIUS = Math.sqrt(3) * 1.04;

/** `flat`: a see-through fill lying in a plane, such as a 2D inequality's shading on the
 *  floor. It keeps its own opacity and never hides what is drawn after it. */
export type Surface = { id: string; mesh: SurfaceMesh; color: RGB; alpha: number; flat?: boolean };
export type Curve3 = { id: string; paths: Pt3[][]; color: RGB; alpha: number; width: number };
export type Points3 = { id: string; points: Pt3[]; color: RGB; size: number; alpha?: number; shape?: PointShape; outline?: boolean };
const hasColor = (p: Pt3) => !!p.c;
/** Opacity of a surface when surfaces are see-through. */
const TRANSLUCENT_ALPHA = 0.45;
/** `fov` is the vertical field of view in radians; 0 is an orthographic view. `lit` shades
 * surfaces by a light that turns with the camera; `translucent` lets them be seen through. */
export type Camera = {
  azimuth: number; elevation: number; half: number; width: number; height: number; dpr: number;
  fov?: number; lit?: boolean; rich?: boolean; translucent?: boolean;
  /** Multiplies the width of graphs' lines and the size of points (projector mode). */
  scale?: number;
};
/** A place whose visibility the owner wants to know (a number on an axis, a labelled point). */
export type Probe = { key: string; p: Pt3 };
/** More probes than this in one frame are not asked about and count as visible. */
const MAX_PROBES = 256;
/** Lines sit this far in front of the surfaces they lie on (in clip depth); where they meet, a graph's
 *  line covers an axis, and an axis covers the grid. */
const GRID_BIAS = 0.0004, AXIS_BIAS = 0.0006, CURVE_BIAS = 0.0008;
const DEFAULT_FOV = fieldOfView(0.5);
/** Below this field of view the camera is far enough away to treat as orthographic. */
const MIN_FOV = 0.02;

/** Interleaved point positions (and colors, when any point has one) for instanced drawing. */
function pointData(points: readonly Pt3[], colored: boolean, fallback: RGB): Float32Array {
  const stride = colored ? 7 : 3, out = new Float32Array(points.length * stride);
  for (let i = 0, o = 0; i < points.length; i++, o += stride) {
    const q = points[i];
    out[o] = q.x; out[o + 1] = q.y; out[o + 2] = q.z;
    if (colored) { const c = q.c ?? fallback; out[o + 3] = c[0]; out[o + 4] = c[1]; out[o + 5] = c[2]; out[o + 6] = c[3] ?? 1; }
  }
  return out;
}

/** Where the camera sits, in cube half-widths, for a pane of the given aspect. An orthographic
 * camera only needs a direction; it sits just outside the frame. */
function eyePosition(cam: Pick<Camera, "azimuth" | "elevation" | "width" | "height" | "fov">) {
  const aspect = cam.width / Math.max(1, cam.height);
  const fov = cam.fov ?? DEFAULT_FOV;
  const halfY = fov / 2, halfX = Math.atan(Math.tan(halfY) * aspect);
  const dist = fov < MIN_FOV ? FRAME_RADIUS * 3 : FRAME_RADIUS / Math.sin(Math.min(halfY, halfX));
  const { azimuth: az, elevation: el } = cam;
  return { dist, eye: [dist * Math.cos(el) * Math.cos(az), dist * Math.cos(el) * Math.sin(az), dist * Math.sin(el)] };
}

function program(gl: WebGL2RenderingContext, vs: string, fs: string) {
  const p = gl.createProgram()!;
  for (const [type, src] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]] as const) {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? "shader");
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? "link");
  const u: Record<string, WebGLUniformLocation | null> = {};
  for (let i = 0; i < (gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) as number); i++) {
    const name = gl.getActiveUniform(p, i)!.name;
    u[name] = gl.getUniformLocation(p, name);
  }
  return { p, u };
}

/** Hold-over after the last interaction before the renderer settles to full quality. */
const INTERACTION_HOLD_MS = 150;

type Target = { fbo: WebGLFramebuffer; color: WebGLRenderbuffer; depth: WebGLRenderbuffer; w: number; h: number };
type Cached = { item: Item; half: number | undefined; color: RGB };

/** Middle of the bounding box of a mesh's positions (x, y, z triples). */
export function meshCenter(positions: ArrayLike<number>): [number, number, number] {
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i + 2 < positions.length; i += 3) {
    for (let k = 0; k < 3; k++) {
      const v = positions[i + k];
      if (v < lo[k]) lo[k] = v;
      if (v > hi[k]) hi[k] = v;
    }
  }
  return lo[0] > hi[0] ? [0, 0, 0] : [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2];
}

/** Where a world point falls in depth under `mvp` (positions are divided by `half` first, as the
 *  vertex shader does): larger is farther from the viewer, whether the projection is perspective or not. */
export function viewDepth(mvp: ArrayLike<number>, half: number, [x, y, z]: [number, number, number]) {
  const [px, py, pz] = [x / half, y / half, z / half];
  const w = px * mvp[3] + py * mvp[7] + pz * mvp[11] + mvp[15];
  const clipZ = px * mvp[2] + py * mvp[6] + pz * mvp[10] + mvp[14];
  return w > 1e-9 ? clipZ / w : clipZ;
}

type Item = {
  vao: WebGLVertexArrayObject;
  bufs: WebGLBuffer[];
  count: number;
  /** Present for indexed meshes: `count` is then the number of indices. */
  indexType?: number;
  color: RGB;
  alpha: number;
  width?: number;
  size?: number;
  colored?: boolean;
  transparentColors?: boolean;
  shape?: PointShape;
  outline?: boolean;
  flat?: boolean;
  /** Middle of the mesh's bounding box, in world units: what translucent surfaces are ordered by. */
  center?: [number, number, number];
};

/** The cube's 12 edges as pairs of corners (±1 per axis). */
const EDGES: [number[], number[]][] = (() => {
  const out: [number[], number[]][] = [];
  for (const a of [-1, 1]) for (const b of [-1, 1]) {
    out.push([[-1, a, b], [1, a, b]], [[a, -1, b], [a, 1, b]], [[a, b, -1], [a, b, 1]]);
  }
  return out;
})();

/** Whether an edge of the cube is drawn: all but those between two faces that both look at the viewer, which
 *  would cross in front of the graph. With `eye` in half-widths, a face looks at a perspective viewer who is
 *  beyond its plane; an orthographic viewer (`flat`) only has a direction. From straight above only the top
 *  face does, so its whole outline stays. */
export function edgeShown([p, q]: readonly [number[], number[]], eye: number[], flat: boolean): boolean {
  const reach = flat ? 0.01 * Math.hypot(...eye) : 1;
  return [0, 1, 2].filter((i) => p[i] === q[i] && p[i] * eye[i] > reach).length < 2;
}

export class Renderer3D {
  private gl: WebGL2RenderingContext;
  private surf;
  private line;
  private pt;
  private surfaces: Item[] = [];
  private lines: Item[] = [];
  private points: Item[] = [];
  /** Guides: the grid on the cube faces or the complex plane, the box edges, and the axes. */
  private grids: [Item | null, Item | null] = [null, null];
  /** The same grid through the origin, shown from straight above so it meets the numbers on the axes. */
  private level: Item | null = null;
  private gridAtZero = false;
  private edges: Item[] = [];
  private axes: Item | null = null;
  private ticks: Item | null = null;
  /** Tick positions along every axis, in world units, and the cube they were made for. */
  private tickValues: number[] = [];
  private tickKey = "";
  /** Uploaded lines and points by the identity of their source arrays, like `uploaded` for meshes. */
  private uploadedLines = new Map<object, Cached>();
  private uploadedPoints = new Map<object, Cached>();
  private mvp: M4 = new Float32Array(16);
  private mvpOut: M4 = new Float32Array(16);
  private proj: M4 = new Float32Array(16);
  private view: M4 = new Float32Array(16);
  /** Multisampled target used at rest, and a single-sample one for reduced-scale frames. */
  private msaa: Target | null = null;
  private plain: Target | null = null;
  private samples = 0;
  private msaaFailed: { w: number; h: number } | null = null;
  private interacting = false;
  /** An export draws at full quality even while the view is being driven. */
  forceRest = false;
  private holdTimer: ReturnType<typeof setTimeout> | undefined;
  private probe: ReturnType<typeof program> | null = null;
  private asked: { keys: string[]; queries: WebGLQuery[]; frame: number; stale: boolean } | null = null;
  private covered = new Set<string>();
  /** Changes whenever a probe appears from behind a surface or goes behind one. */
  seenVersion = 0;
  /** Called when `sees` has new answers; `stale` when the view moved on since they were asked for. */
  onSeen: ((stale: boolean) => void) | null = null;
  /** Called when a held-over interaction ends, so the owner repaints at full quality. A lost
   * context is recovered by the owner, which builds a new renderer and replays the scene. */
  onSettle: (() => void) | null = null;
  paper: RGB = [1, 1, 1];
  rule: RGB = [0.8, 0.8, 0.8];
  axis: RGB = [0.2, 0.2, 0.2];
  grid: RGB = [0.9, 0.9, 0.9];

  constructor(readonly canvas: HTMLCanvasElement) {
    // Antialiasing is done by our own multisampled target so it can be switched off
    // while the camera moves; the context attribute cannot change after creation.
    const gl = canvas.getContext("webgl2", { antialias: false, premultipliedAlpha: false });
    if (!gl) throw new Error("WebGL2 is not available");
    this.gl = gl;
    this.surf = program(gl, SURF_VS, SURF_FS);
    this.line = program(gl, LINE_VS, LINE_FS);
    this.pt = program(gl, PT_VS, PT_FS);
    this.samples = Math.min(4, (gl.getParameter(gl.MAX_SAMPLES) as number) || 0);
    canvas.addEventListener("webglcontextlost", this.onLost);
  }

  private onLost = (e: Event) => e.preventDefault();

  /** Tell the renderer the view is being driven (orbit, zoom, pinch). Frames drawn meanwhile skip
   * multisampling and, on very large canvases, render at reduced scale. `false` starts a short
   * hold, then `onSettle` fires and the next draw is full quality. Calling `true` again cancels it. */
  setInteracting(on: boolean) {
    clearTimeout(this.holdTimer);
    this.holdTimer = undefined;
    if (on) { this.interacting = true; return; }
    if (!this.interacting) return;
    this.holdTimer = setTimeout(() => {
      this.holdTimer = undefined;
      this.interacting = false;
      this.onSettle?.();
    }, INTERACTION_HOLD_MS);
  }

  /** A framebuffer with a color and depth renderbuffer of the given size and sample count. */
  private target(old: Target | null, w: number, h: number, samples: number): Target | null {
    const gl = this.gl;
    if (old && old.w === w && old.h === h) return old;
    if (old) this.freeTarget(old);
    // Errors left by earlier calls must not be mistaken for this allocation failing.
    for (let i = 0; i < 16 && gl.getError() !== gl.NO_ERROR; i++);
    const fbo = gl.createFramebuffer()!, color = gl.createRenderbuffer()!, depth = gl.createRenderbuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.bindRenderbuffer(gl.RENDERBUFFER, color);
    gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, gl.RGBA8, w, h);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, color);
    gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
    gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, gl.DEPTH_COMPONENT24, w, h);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth);
    gl.bindRenderbuffer(gl.RENDERBUFFER, null);
    const t = { fbo, color, depth, w, h };
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE || gl.getError() !== gl.NO_ERROR) {
      this.freeTarget(t);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      return null;
    }
    return t;
  }
  private freeTarget(t: Target) {
    this.gl.deleteFramebuffer(t.fbo);
    this.gl.deleteRenderbuffer(t.color);
    this.gl.deleteRenderbuffer(t.depth);
  }

  private free(items: (Item | null)[]) {
    for (const it of items) {
      if (!it) continue;
      it.bufs.forEach((b) => this.gl.deleteBuffer(b));
      this.gl.deleteVertexArray(it.vao);
    }
  }

  private segments(paths: Pt3[][], color: RGB, alpha: number, width: number, half?: number): Item {
    const gl = this.gl;
    let n = 0;
    for (const p of paths) n += Math.max(0, p.length - 1);
    const a = new Float32Array(n * 3), b = new Float32Array(n * 3);
    const colored = paths.some((p) => p.some(hasColor));
    const ca = new Float32Array(colored ? n * 4 : 0), cb = new Float32Array(colored ? n * 4 : 0);
    let k = 0;
    for (const path of paths)
      for (let i = 1; i < path.length; i++) {
        const from = path[i - 1], to = path[i];
        let p = from, q = to;
        if (half !== undefined) {
          const clipped = clipSegment3D(from, to, half);
          if (!clipped) continue;
          [p, q] = clipped;
        }
        if (!Number.isFinite(p.x + p.y + p.z + q.x + q.y + q.z)) continue;
        const o = k * 3;
        a[o] = p.x; a[o + 1] = p.y; a[o + 2] = p.z;
        b[o] = q.x; b[o + 1] = q.y; b[o + 2] = q.z;
        if (colored) {
          // Colors follow each segment's clipped ends along the original segment.
          const dx = to.x - from.x, dy = to.y - from.y, dz = to.z - from.z;
          const len2 = dx * dx + dy * dy + dz * dz || 1;
          const c0 = from.c ?? color, c1 = to.c ?? color;
          for (let e = 0; e < 2; e++) {
            const r = e ? q : p, target = e ? cb : ca;
            const t = Math.max(0, Math.min(1, ((r.x - from.x) * dx + (r.y - from.y) * dy + (r.z - from.z) * dz) / len2));
            const offset = k * 4;
            target[offset] = c0[0] + (c1[0] - c0[0]) * t;
            target[offset + 1] = c0[1] + (c1[1] - c0[1]) * t;
            target[offset + 2] = c0[2] + (c1[2] - c0[2]) * t;
            target[offset + 3] = (c0[3] ?? 1) + ((c1[3] ?? 1) - (c0[3] ?? 1)) * t;
          }
        }
        k++;
      }
    const vao = gl.createVertexArray()!;
    gl.bindVertexArray(vao);
    const bufs = (colored ? [a, b, ca, cb] : [a, b]).map((data, loc) => {
      const buf = gl.createBuffer()!;
      gl.bindBuffer(gl.ARRAY_BUFFER, buf);
      const width = loc < 2 ? 3 : 4;
      gl.bufferData(gl.ARRAY_BUFFER, data.subarray(0, k * width), gl.STATIC_DRAW);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, width, gl.FLOAT, false, 0, 0);
      gl.vertexAttribDivisor(loc, 1);
      return buf;
    });
    gl.bindVertexArray(null);
    return { vao, bufs, count: k, color, alpha, width, colored };
  }

  setGuides(half: number, step: number, showGrid = true, ticks: number[] = [], showAxes = true, gridAtZero = false) {
    this.free([...this.grids, this.level, ...this.edges, this.axes]);
    this.tickValues = ticks;
    this.tickKey = "";
    this.gridAtZero = gridAtZero;
    const h = half;
    const grid = (z: number) => {
      const lines: Pt3[][] = [];
      for (const v of gridValues(-h, h, step)) {
        if (z === 0 && showAxes && Math.abs(v) <= step * 1e-9) continue;
        lines.push([{ x: v, y: -h, z }, { x: v, y: h, z }], [{ x: -h, y: v, z }, { x: h, y: v, z }]);
      }
      return lines.length ? this.segments(lines, this.grid, 1, 1) : null;
    };
    this.grids = showGrid ? (gridAtZero ? [grid(0), null] : [grid(-h), grid(h)]) : [null, null];
    this.level = showGrid && !gridAtZero ? grid(0) : null;
    const c = ([x, y, z]: number[]) => ({ x: x * h, y: y * h, z: z * h });
    this.edges = EDGES.map(([p, q]) => this.segments([[c(p), c(q)]], this.rule, 1, 1.2));
    this.axes = showAxes ? this.segments([[c([-1, 0, 0]), c([1, 0, 0])], [c([0, -1, 0]), c([0, 1, 0])], [c([0, 0, -1]), c([0, 0, 1])]], this.axis, 1, 2) : null;
  }

  /** GPU buffers of each uploaded mesh: a scene update re-uploads only meshes that changed. */
  private uploaded = new Map<object, Item>();
  setScene(surfaces: Surface[], curves: Curve3[], points: Points3[], half?: number) {
    const gl = this.gl;
    const previous = this.uploaded;
    this.uploaded = new Map();
    this.surfaces = surfaces.map((s) => {
      const reused = previous.get(s.mesh) ?? this.uploaded.get(s.mesh);
      if (reused) {
        previous.delete(s.mesh);
        const item = { ...reused, color: s.color, alpha: s.alpha, flat: !!s.flat };
        this.uploaded.set(s.mesh, item);
        return item;
      }
      const vao = gl.createVertexArray()!;
      gl.bindVertexArray(vao);
      // Corners that agree in every attribute share a vertex; the rest stay as they were.
      const welded = weldMesh(s.mesh.positions, s.mesh.normals, s.mesh.colors);
      const { positions, normals, colors } = welded ?? s.mesh;
      const rgba = !!colors && colors.length * 3 === positions.length * 4;
      let transparentColors = false;
      if (rgba) for (let i = 0; i < colors!.length; i += 4) {
        if (colors![i] >= 0 && colors![i + 3] < 1) { transparentColors = true; break; }
      }
      const bufs = (colors ? [positions, normals, colors] : [positions, normals]).map((data, loc) => {
        const buf = gl.createBuffer()!;
        gl.bindBuffer(gl.ARRAY_BUFFER, buf);
        gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
        gl.enableVertexAttribArray(loc);
        gl.vertexAttribPointer(loc, loc === 2 && rgba ? 4 : 3, gl.FLOAT, false, 0, 0);
        return buf;
      });
      let count = positions.length / 3, indexType: number | undefined;
      if (welded) {
        const ib = gl.createBuffer()!;
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib); // captured by the VAO
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, welded.indices, gl.STATIC_DRAW);
        bufs.push(ib);
        count = welded.indices.length;
        indexType = welded.indices instanceof Uint16Array ? gl.UNSIGNED_SHORT : gl.UNSIGNED_INT;
      }
      gl.bindVertexArray(null);
      const item: Item = { vao, bufs, count, indexType, color: s.color, alpha: s.alpha, colored: !!colors, transparentColors, flat: !!s.flat, center: meshCenter(positions) };
      this.uploaded.set(s.mesh, item);
      return item;
    });
    this.free([...previous.values()]);
    this.lines = this.reuse(this.uploadedLines, (u) => (this.uploadedLines = u), curves, (c) => c.paths, half,
      (c) => c.color, (c) => this.segments(c.paths, c.color, c.alpha, c.width, half), (c) => ({ color: c.color, alpha: c.alpha, width: c.width }));
    this.points = this.reuse(this.uploadedPoints, (u) => (this.uploadedPoints = u), points, (p) => p.points, undefined,
      (p) => p.color, (p) => this.pointItem(p), (p) => ({ color: p.color, alpha: p.alpha ?? 1, size: p.size, shape: p.shape, outline: p.outline }));
  }

  /** Items for `rows`, re-using the GPU buffers of any whose source array (and clip box) is
   * unchanged. Colors only matter to colored data, which interpolates toward the row color. */
  private reuse<R>(
    previous: Map<object, Cached>, commit: (next: Map<object, Cached>) => void, rows: R[],
    key: (r: R) => object, half: number | undefined, color: (r: R) => RGB, build: (r: R) => Item, style: (r: R) => Partial<Item>,
  ): Item[] {
    const next = new Map<object, Cached>();
    const out = rows.map((r) => {
      const k = key(r), c = color(r);
      const hit = previous.get(k) ?? next.get(k);
      if (hit && hit.half === half && (!hit.item.colored || hit.color.every((v, i) => v === c[i]))) {
        previous.delete(k);
        const item = { ...hit.item, ...style(r) };
        next.set(k, { item, half, color: hit.color });
        return item;
      }
      const item = build(r);
      // The same source drawn with a different color or clip gets its own, separately tracked buffers.
      next.set(next.has(k) ? {} : k, { item, half, color: c });
      return item;
    });
    const live = new Set([...next.values()].map((v) => v.item.vao));
    this.free([...previous.values()].map((v) => v.item).filter((it) => !live.has(it.vao)));
    commit(next);
    return out;
  }

  private pointItem(p: Points3): Item {
    const gl = this.gl;
    const vao = gl.createVertexArray()!, buf = gl.createBuffer()!;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    const colored = p.points.some(hasColor), stride = colored ? 7 : 3;
    gl.bufferData(gl.ARRAY_BUFFER, pointData(p.points, colored, p.color), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, stride * 4, 0);
    gl.vertexAttribDivisor(0, 1);
    if (colored) {
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 4, gl.FLOAT, false, stride * 4, 12);
      gl.vertexAttribDivisor(1, 1);
    }
    gl.bindVertexArray(null);
    return { vao, bufs: [buf], count: p.points.length, color: p.color, alpha: p.alpha ?? 1, size: p.size, colored, shape: p.shape, outline: p.outline };
  }

  /** Model-view-projection for the unit cube; also used to place 2D labels. The returned array
   * is reused: it is valid until the next call. */
  matrix(cam: Camera) {
    return this.compose(cam, this.mvpOut);
  }
  private compose(cam: Camera, out: M4, eyeInfo = eyePosition(cam)) {
    const { dist, eye } = eyeInfo;
    const aspect = cam.width / Math.max(1, cam.height), fov = cam.fov ?? DEFAULT_FOV;
    const near = Math.max(0.05, dist - FRAME_RADIUS - 1), far = dist + FRAME_RADIUS + 1;
    // The orthographic frame fits the same sphere the perspective one does, so the cube
    // keeps its size as the perspective slider moves.
    const projection = fov < MIN_FOV ? orthographic(this.proj, FRAME_RADIUS / Math.min(1, aspect), aspect, near, far) : perspective(this.proj, fov, aspect, near, far);
    return mul(out, projection, lookAtOrigin(this.view, eye[0], eye[1], eye[2]));
  }

  /** Tick marks stand across each axis and face the camera, so they are rebuilt only when the
   * camera turns enough to change their direction. They are real geometry, hidden by surfaces
   * in front of them like the axis they mark. */
  private tickMarks(cam: Camera, eye: number[]) {
    const key = `${cam.half}|${this.tickValues.length}|${cam.azimuth.toFixed(3)}|${cam.elevation.toFixed(3)}`;
    if (key === this.tickKey) return this.ticks;
    this.tickKey = key;
    this.free([this.ticks]);
    this.ticks = null;
    if (!this.tickValues.length) return null;
    const h = cam.half, reach = 0.022 * h, marks: Pt3[][] = [];
    for (let axis = 0; axis < 3; axis++) {
      // Across the axis and across the line of sight: cross(axis, eye).
      const d = [0, 0, 0];
      d[(axis + 1) % 3] = -eye[(axis + 2) % 3];
      d[(axis + 2) % 3] = eye[(axis + 1) % 3];
      const l = Math.hypot(d[0], d[1], d[2]);
      if (!(l > 1e-9)) continue;
      for (const v of this.tickValues) {
        const p = [0, 0, 0], q = [0, 0, 0];
        for (let i = 0; i < 3; i++) { p[i] = (d[i] / l) * reach; q[i] = -p[i]; }
        p[axis] = q[axis] = v;
        marks.push([{ x: p[0], y: p[1], z: p[2] }, { x: q[0], y: q[1], z: q[2] }]);
      }
    }
    return (this.ticks = marks.length ? this.segments(marks, this.axis, 1, 1.5) : null);
  }

  /** False when a solid surface hid the probe `key` in a recent frame. */
  sees(key: string) { return !this.covered.has(key); }

  /** Ask the GPU which probes the solid surfaces drawn so far hide. The answers arrive a frame or two later. */
  private ask(probes: readonly Probe[], half: number, mvp: M4, w: number, h: number) {
    const gl = this.gl;
    if (this.asked) { this.asked.stale = true; return; }
    if (!probes.length) return;
    this.probe ??= program(gl, PROBE_VS, PROBE_FS);
    gl.useProgram(this.probe.p);
    gl.bindVertexArray(null);
    gl.uniformMatrix4fv(this.probe.u.u_mvp, false, mvp);
    gl.uniform2f(this.probe.u.u_res, w, h);
    gl.colorMask(false, false, false, false);
    gl.depthMask(false);
    const some = probes.slice(0, MAX_PROBES);
    const queries = some.map(({ p }) => {
      const query = gl.createQuery()!;
      gl.uniform3f(this.probe!.u.u_p, p.x / half, p.y / half, p.z / half);
      gl.beginQuery(gl.ANY_SAMPLES_PASSED, query);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      gl.endQuery(gl.ANY_SAMPLES_PASSED);
      return query;
    });
    gl.depthMask(true);
    gl.colorMask(true, true, true, true);
    const asked = { keys: some.map((p) => p.key), queries, frame: 0, stale: false };
    const read = () => {
      if (gl.isContextLost()) { this.asked = null; return; }
      if (!queries.every((q) => gl.getQueryParameter(q, gl.QUERY_RESULT_AVAILABLE))) { asked.frame = requestAnimationFrame(read); return; }
      this.asked = null;
      const changed = this.cover(asked.keys.filter((_, i) => !gl.getQueryParameter(queries[i], gl.QUERY_RESULT)));
      queries.forEach((q) => gl.deleteQuery(q));
      if (changed || asked.stale) this.onSeen?.(asked.stale);
    };
    asked.frame = requestAnimationFrame(read);
    this.asked = asked;
  }
  private cover(keys: string[]) {
    if (keys.length === this.covered.size && keys.every((k) => this.covered.has(k))) return false;
    this.covered = new Set(keys);
    this.seenVersion++;
    return true;
  }
  private forgetAsked() {
    if (!this.asked) return;
    cancelAnimationFrame(this.asked.frame);
    this.asked.queries.forEach((q) => this.gl.deleteQuery(q));
    this.asked = null;
  }

  draw(cam: Camera, probes: readonly Probe[] = []) {
    const gl = this.gl;
    if (gl.isContextLost()) return;
    const w = Math.max(1, Math.round(cam.width * cam.dpr)), h = Math.max(1, Math.round(cam.height * cam.dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    // Choose where to render: a multisampled target at rest, the canvas itself while the view is
    // moving, or a smaller single-sample target (stretched on resolve) on very large canvases.
    const moving = this.interacting && !this.forceRest;
    const scale = renderScale(w * h, moving);
    const vw = scale < 1 ? Math.max(1, Math.round(w * scale)) : w, vh = scale < 1 ? Math.max(1, Math.round(h * scale)) : h;
    let target: Target | null = null, smooth = false;
    if (!moving && this.samples >= 2 && !(this.msaaFailed?.w === w && this.msaaFailed.h === h)) {
      this.msaa = this.target(this.msaa, w, h, this.samples);
      // A failure at this size draws straight to the canvas; another size is tried again.
      this.msaaFailed = this.msaa ? null : { w, h };
      target = this.msaa;
    } else if (scale < 1) {
      this.plain = this.target(this.plain, vw, vh, 0);
      target = this.plain;
      smooth = true;
    }
    if (!target) { gl.bindFramebuffer(gl.FRAMEBUFFER, null); }
    else gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
    const rw = target && smooth ? vw : w, rh = target && smooth ? vh : h;
    const dpr = cam.dpr * (rw / w);
    gl.viewport(0, 0, rw, rh);
    gl.clearColor(this.paper[0], this.paper[1], this.paper[2], 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.BLEND);
    gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    const eyeInfo = eyePosition(cam), { eye } = eyeInfo;
    const mvp = this.compose(cam, this.mvp, eyeInfo);
    this.scene(cam, mvp, eye, rw, rh, dpr, probes);
    gl.bindVertexArray(null);
    if (target) {
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, target.fbo);
      gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, null);
      gl.blitFramebuffer(0, 0, rw, rh, 0, 0, w, h, gl.COLOR_BUFFER_BIT, smooth ? gl.LINEAR : gl.NEAREST);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    }
  }

  private scene(cam: Camera, mvp: M4, eye: number[], w: number, h: number, dpr: number, probes: readonly Probe[]) {
    const gl = this.gl;
    const lineDraw = (items: (Item | null)[], bias: number, clip = false) => {
      gl.useProgram(this.line.p);
      gl.uniformMatrix4fv(this.line.u.u_mvp, false, mvp);
      gl.uniform2f(this.line.u.u_res, w, h);
      gl.uniform1f(this.line.u.u_half, cam.half);
      gl.uniform1f(this.line.u.u_clip, clip ? 1 : 0);
      gl.uniform1f(this.line.u.u_bias, bias);
      const thick = clip ? dpr * (cam.scale ?? 1) : dpr;
      for (const it of items) {
        if (!it?.count) continue;
        gl.bindVertexArray(it.vao);
        gl.uniform4f(this.line.u.u_color, it.color[0], it.color[1], it.color[2], it.alpha);
        gl.uniform1f(this.line.u.u_width, (it.width ?? 1) * thick);
        gl.uniform1f(this.line.u.u_vary, it.colored ? 1 : 0);
        gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, it.count);
      }
    };
    // In a complex plot the grid lies at z = 0. The usual cube grid is on the face away from the camera.
    const flat = (cam.fov ?? DEFAULT_FOV) < MIN_FOV, above = Math.cos(cam.elevation) < 2e-3;
    const grid = above && this.level ? this.level : this.grids[this.gridAtZero || eye[2] >= 0 ? 0 : 1];
    lineDraw([grid, ...this.edges.filter((_, i) => edgeShown(EDGES[i], eye, flat))], GRID_BIAS);
    lineDraw([this.axes, this.tickMarks(cam, eye)], AXIS_BIAS);
    this.drawSurfaces(cam, mvp, w, h, dpr, probes, () => { lineDraw(this.lines, CURVE_BIAS, true); this.drawPoints(mvp, cam, w, h, dpr); });
  }

  private drawSurfaces(cam: Camera, mvp: M4, w: number, h: number, dpr: number, probes: readonly Probe[], drawGraphs: () => void) {
    const gl = this.gl;
    gl.useProgram(this.surf.p);
    gl.uniformMatrix4fv(this.surf.u.u_mvp, false, mvp);
    gl.uniform1f(this.surf.u.u_half, cam.half);
    // A key light above and to the left of the viewer, so it turns with the camera.
    const lx = Math.cos(cam.elevation + 0.6) * Math.cos(cam.azimuth - 0.5),
      ly = Math.cos(cam.elevation + 0.6) * Math.sin(cam.azimuth - 0.5),
      lz = Math.sin(cam.elevation + 0.6);
    gl.uniform3f(this.surf.u.u_light, lx, ly, lz);
    // The direction from the scene toward the viewer, for the enhanced lighting's edge and depth cues.
    gl.uniform3f(this.surf.u.u_view, Math.cos(cam.elevation) * Math.cos(cam.azimuth), Math.cos(cam.elevation) * Math.sin(cam.azimuth), Math.sin(cam.elevation));
    gl.uniform1f(this.surf.u.u_rich, cam.rich ? 1 : 0);
    gl.uniform3f(this.surf.u.u_paper, this.paper[0], this.paper[1], this.paper[2]);
    const draw = (it: Item, alpha: number) => {
      gl.bindVertexArray(it.vao);
      // Without a color buffer the attribute reads this constant: "no color, use the row's".
      if (!it.colored) gl.vertexAttrib4f(2, -1, -1, -1, 1);
      gl.uniform4f(this.surf.u.u_color, it.color[0], it.color[1], it.color[2], alpha);
      if (it.indexType !== undefined) gl.drawElements(gl.TRIANGLES, it.count, it.indexType, 0);
      else gl.drawArrays(gl.TRIANGLES, 0, it.count);
    };
    const lit = cam.lit === false ? 0 : 1;
    gl.uniform1f(this.surf.u.u_lit, lit);
    // Surfaces that let something show through are drawn after the solid ones, far to near, so
    // each blends over what is behind it whatever order the rows are in.
    const see = (it: Item) => cam.translucent || it.alpha < 1 || it.transparentColors;
    // Surfaces step back in depth by as much as they fall away across a line's width, so a line drawn on a
    // steep slope is not half buried in it.
    gl.enable(gl.POLYGON_OFFSET_FILL);
    gl.polygonOffset(1 + dpr, 1);
    const solid = this.surfaces.filter((it) => !it.flat && !see(it));
    for (const it of solid) draw(it, it.alpha);
    if (solid.length) this.ask(probes, cam.half, mvp, w, h);
    else { this.forgetAsked(); this.cover([]); }
    const glass = this.surfaces.filter((it) => !it.flat && see(it));
    // Flat fills are in plain color as in 2D and leave the depth buffer alone, so the solid surfaces in
    // front hide them and the curves and points drawn next stay on top. See-through surfaces come last:
    // everything behind them shows through.
    gl.useProgram(this.surf.p);
    gl.depthMask(false);
    gl.uniform1f(this.surf.u.u_lit, -1);
    for (const it of this.surfaces) if (it.flat) draw(it, it.alpha);
    gl.depthMask(true);
    drawGraphs();
    gl.useProgram(this.surf.p);
    gl.uniform1f(this.surf.u.u_lit, lit);
    const depth = (it: Item) => (it.center ? viewDepth(mvp, cam.half, it.center) : 0);
    glass.sort((a, b) => depth(b) - depth(a));
    gl.depthMask(false);
    for (const it of glass) {
      if (cam.translucent) {
        // "Translucent surfaces": every layer of a surface shows, front and back.
        draw(it, it.alpha * TRANSLUCENT_ALPHA);
        continue;
      }
      // A surface with its own opacity shows only its nearest layer (blending its faces in mesh
      // order would stripe it): write its depth alone first, then color where it matches.
      gl.colorMask(false, false, false, false);
      gl.depthMask(true);
      draw(it, it.alpha);
      gl.colorMask(true, true, true, true);
      gl.depthMask(false);
      gl.depthFunc(gl.LEQUAL);
      draw(it, it.alpha);
      gl.depthFunc(gl.LESS);
    }
    gl.disable(gl.POLYGON_OFFSET_FILL);
    gl.depthMask(true);
  }

  private drawPoints(mvp: M4, cam: Camera, w: number, h: number, dpr: number) {
    const gl = this.gl;
    const scale = dpr * (cam.scale ?? 1);
    gl.useProgram(this.pt.p);
    gl.uniformMatrix4fv(this.pt.u.u_mvp, false, mvp);
    gl.uniform2f(this.pt.u.u_res, w, h);
    gl.uniform1f(this.pt.u.u_half, cam.half);
    gl.uniform4f(this.pt.u.u_fill, this.paper[0], this.paper[1], this.paper[2], 1);
    for (const it of this.points) {
      gl.bindVertexArray(it.vao);
      const shape = POINT_SHAPE_CODES[it.shape ?? "point"], size = (it.size ?? 5) * scale, outline = it.outline ? 2 * scale : 0;
      gl.uniform4f(this.pt.u.u_color, it.color[0], it.color[1], it.color[2], it.alpha);
      gl.uniform1f(this.pt.u.u_size, size);
      // Stars and triangles reach past the radius; the outline adds a halo around them.
      gl.uniform1f(this.pt.u.u_extent, size * 1.4 + outline + 1);
      gl.uniform1i(this.pt.u.u_shape, shape);
      gl.uniform1f(this.pt.u.u_outline, outline);
      gl.uniform1f(this.pt.u.u_ring, shape === 1 ? 2 * scale : 0);
      gl.uniform1f(this.pt.u.u_vary, it.colored ? 1 : 0);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, it.count);
    }
  }

  dispose() {
    clearTimeout(this.holdTimer);
    this.forgetAsked();
    this.canvas.removeEventListener("webglcontextlost", this.onLost);
    this.free([...this.uploaded.values()]);
    this.uploaded.clear();
    this.free([...this.uploadedLines.values()].map((v) => v.item));
    this.free([...this.uploadedPoints.values()].map((v) => v.item));
    this.uploadedLines.clear();
    this.uploadedPoints.clear();
    this.free([...this.grids, this.level, ...this.edges, this.axes, this.ticks]);
    for (const t of [this.msaa, this.plain]) if (t) this.freeTarget(t);
    this.msaa = this.plain = null;
    this.gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}

/** Project a world point to CSS pixels with the renderer's matrix. `w` is the clip-space
 * depth: negative or zero behind the camera. */
export function project(m: Float32Array, p: Pt3, half: number, width: number, height: number) {
  const x = p.x / half, y = p.y / half, z = p.z / half;
  const cx = m[0] * x + m[4] * y + m[8] * z + m[12],
    cy = m[1] * x + m[5] * y + m[9] * z + m[13],
    cw = m[3] * x + m[7] * y + m[11] * z + m[15];
  return { x: ((cx / cw) * 0.5 + 0.5) * width, y: (1 - ((cy / cw) * 0.5 + 0.5)) * height, w: cw };
}
