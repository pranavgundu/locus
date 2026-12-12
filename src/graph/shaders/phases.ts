import type { ShaderProgram } from "./types";

const powers = [
  [0, 0, 0],
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
  [2, 0, 0],
  [0, 2, 0],
  [0, 0, 2],
  [1, 1, 0],
  [1, 0, 1],
  [0, 1, 1],
];
const products = powers.map((a) =>
  powers.map((b) =>
    powers.findIndex((c) => c.every((v, k) => v === a[k] + b[k])),
  ),
);
const phase = (x: number) => Math.atan2(Math.sin(x), Math.cos(x));

/** Reuse these buffers across frames. Taylor coefficients are evaluated in f64
 * in the original expression order, preserving shifted polynomial arguments. */
export class PhaseAnchors {
  readonly uniforms: Float32Array;
  private scratch: Float64Array[];
  private center = [NaN, NaN, NaN];
  constructor(private readonly program: ShaderProgram) {
    this.uniforms = new Float32Array(program.phases.length * 12);
    this.scratch = program.phases.map(
      (p) => new Float64Array(p.tape.length * 10),
    );
  }
  update(center: readonly number[]) {
    if (center.every((x, i) => x === this.center[i])) return this.uniforms;
    this.center = [...center];
    this.program.phases.forEach((p, index) => {
      const data = this.scratch[index];
      p.tape.forEach(([op, a, b, c], i) => {
        const offset = i * 10,
          left = a * 10,
          right = b * 10;
        data.fill(0, offset, offset + 10);
        if (op === 0) data[offset] = c;
        else if (op === 1) {
          data[offset] = center[a];
          data[offset + 1 + a] = 1;
        } else if (op === 2) {
          for (let k = 0; k < 10; k++) data[offset + k] = -data[left + k];
        } else if (op === 3 || op === 4) {
          for (let k = 0; k < 10; k++)
            data[offset + k] =
              data[left + k] + (op === 3 ? 1 : -1) * data[right + k];
        } else {
          for (let k = 0; k < 10; k++)
            for (let j = 0; j < 10; j++) {
              const target = products[k][j];
              if (target >= 0)
                data[offset + target] += data[left + k] * data[right + j];
            }
        }
      });
      const last = (p.tape.length - 1) * 10;
      for (let k = 0; k < 10; k++)
        this.uniforms[index * 12 + k] =
          k === 0 ? phase(data[last]) : data[last + k];
    });
    return this.uniforms;
  }
}
