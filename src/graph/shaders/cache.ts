import type { ShaderProgram } from "./types";
import { PhaseAnchors } from "./phases";
import { fillFragment, implicitFragment } from "./implicit";

export type CompiledShader = {
  program: WebGLProgram;
  u: Record<string, WebGLUniformLocation | null>;
  anchors: PhaseAnchors;
  constants: Float32Array;
  /** The restriction's own numbers (`{x<a}`), for the uniform the mask's renamed program declares. */
  maskConstants: Float32Array;
};
/** What a draw needs: the program plus its pass and restriction. The driver
 * program is shared by every request with the same key. */
export type ShaderSpec = {
  shader: ShaderProgram;
  pass?: "stroke" | "fill";
  mask?: ShaderProgram;
  polar?: boolean;
};
const asSpec = (x: ShaderProgram | ShaderSpec): ShaderSpec => ("shader" in x ? x : { shader: x });
/** (pass, program text, mask text, polar). Numbers are uniforms, in the mask as in the
 * field, so a slider moving inside either leaves the key, and the driver program, alone. */
export function shaderSpecKey(spec: ShaderSpec) {
  const text = (p: ShaderProgram) => p.prelude + p.function;
  return spec.pass === "fill"
    ? "fill\n" + text(spec.shader)
    : (spec.polar ? "stroke-polar\n" : "stroke\n") + text(spec.shader) + (spec.mask ? "\nmask\n" + text(spec.mask) : "");
}
type Pending = {
  source: ShaderProgram;
  compiled: CompiledShader;
  shaders: WebGLShader[];
  ready: boolean;
  failed: boolean;
};

/** Bounded driver-program cache. KHR_parallel_shader_compile keeps first-use
 * driver compilation off the frame's blocking status-query path when available. */
export class ExpressionShaderCache {
  private entries = new Map<string, Pending>();
  private active = new Set<string>();
  private instances = new WeakMap<ShaderProgram, { anchors: PhaseAnchors; constants: Float32Array }>();
  private maskInstances = new WeakMap<ShaderProgram, Float32Array>();
  private maskConstants(mask?: ShaderProgram) {
    if (!mask) return NO_CONSTANTS;
    let packed = this.maskInstances.get(mask);
    if (!packed) this.maskInstances.set(mask, (packed = packConstants(mask.constants)));
    return packed;
  }
  private instance(source: ShaderProgram) {
    let instance = this.instances.get(source);
    if (!instance) {
      instance = { anchors: new PhaseAnchors(source), constants: packConstants(source.constants) };
      this.instances.set(source, instance);
    }
    return instance;
  }
  retain(specs: (ShaderProgram | ShaderSpec)[]) {
    this.active = new Set(specs.map((x) => shaderSpecKey(asSpec(x))));
    this.prune();
  }
  private prune(protect?: string) {
    for (const [key, entry] of this.entries) {
      if (this.entries.size <= this.limit) break;
      if (key !== protect && !this.active.has(key)) {
        if (!entry.failed) this.release(entry);
        this.entries.delete(key);
      }
    }
  }
  private parallel: { COMPLETION_STATUS_KHR: number } | null;
  constructor(
    private readonly gl: WebGL2RenderingContext,
    private readonly onError: (error: Error) => void,
    private readonly onPending: () => void,
    private readonly limit = 32,
  ) {
    this.parallel = gl.getExtension("KHR_parallel_shader_compile");
  }
  private release(entry: Pending) {
    for (const shader of entry.shaders) this.gl.deleteShader(shader);
    entry.shaders = [];
    this.gl.deleteProgram(entry.compiled.program);
  }
  /** True while a program is still compiling: a frame drawn now is incomplete. */
  pending(input: ShaderProgram | ShaderSpec) {
    const entry = this.entries.get(shaderSpecKey(asSpec(input)));
    return !!entry && !entry.ready && !entry.failed;
  }
  get(input: ShaderProgram | ShaderSpec): CompiledShader | null {
    const spec = asSpec(input);
    const source = spec.shader;
    const key = shaderSpecKey(spec);
    let entry = this.entries.get(key);
    const gl = this.gl;
    if (!entry) {
      let program: WebGLProgram | null = null;
      const shaders: WebGLShader[] = [];
      try {
        const fragment =
          spec.pass === "fill"
            ? fillFragment(source)
            : implicitFragment(source, { mask: spec.mask, polar: spec.polar });
        program = gl.createProgram();
        if (!program)
          throw new Error("Unable to allocate expression shader program");
        const vertex = `#version 300 es
void main() { gl_Position=vec4(gl_VertexID==0||gl_VertexID==2?-1.0:1.0,gl_VertexID<2?-1.0:1.0,0.0,1.0); }`;
        for (const [type, text] of [
          [gl.VERTEX_SHADER, vertex],
          [gl.FRAGMENT_SHADER, fragment],
        ] as const) {
          const shader = gl.createShader(type);
          if (!shader) throw new Error("Unable to allocate expression shader");
          shaders.push(shader);
          gl.shaderSource(shader, text);
          gl.compileShader(shader);
          gl.attachShader(program, shader);
        }
        gl.linkProgram(program);
        entry = {
          source,
          compiled: { program, u: {}, ...this.instance(source), maskConstants: this.maskConstants(spec.mask) },
          shaders,
          ready: false,
          failed: false,
        };
        this.entries.set(key, entry);
      } catch (error) {
        shaders.forEach((s) => gl.deleteShader(s));
        if (program) gl.deleteProgram(program);
        this.onError(error instanceof Error ? error : new Error(String(error)));
        return null;
      }
    }
    this.entries.delete(key);
    entry.source = source;
    this.entries.set(key, entry);
    this.prune(key);
    if (entry.failed) return null;
    if (!entry.ready) {
      if (
        this.parallel &&
        !gl.getProgramParameter(
          entry.compiled.program,
          this.parallel.COMPLETION_STATUS_KHR,
        )
      ) {
        this.onPending();
        return null;
      }
      if (!gl.getProgramParameter(entry.compiled.program, gl.LINK_STATUS)) {
        const reason =
          entry.shaders
            .map((s) => gl.getShaderInfoLog(s))
            .filter(Boolean)
            .join("\n") ||
          gl.getProgramInfoLog(entry.compiled.program) ||
          "Expression shader link failed";
        this.release(entry);
        entry.failed = true;
        this.onError(new Error(reason));
        return null;
      }
      for (
        let i = 0;
        i < gl.getProgramParameter(entry.compiled.program, gl.ACTIVE_UNIFORMS);
        i++
      ) {
        const name = gl.getActiveUniform(entry.compiled.program, i)!.name;
        entry.compiled.u[name.replace(/\[0\]$/u, "")] = gl.getUniformLocation(
          entry.compiled.program,
          name,
        );
      }
      for (const shader of entry.shaders) {
        gl.detachShader(entry.compiled.program, shader);
        gl.deleteShader(shader);
      }
      entry.shaders = [];
      entry.ready = true;
    }
    // A driver program is shared by all instances of this expression shape.
    // Numeric values and f64 phase tapes belong to the instance being drawn, so
    // each call returns its own view over the shared program and locations.
    return { ...entry.compiled, ...this.instance(source), maskConstants: this.maskConstants(spec.mask) };
  }
  dispose() {
    for (const entry of this.entries.values())
      if (!entry.failed) this.release(entry);
    this.entries.clear();
  }
}

const NO_CONSTANTS = new Float32Array(0);

function packConstants(values: number[] = []): Float32Array {
  const packed = new Float32Array(Math.ceil(values.length / 4) * 4);
  packed.set(values);
  return packed;
}
