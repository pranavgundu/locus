import type { Pt } from "../lib/types";
import type { RGB } from "./colors";
import type { ShaderProgram } from "./shaders/types";

export type LineLayer = {
  kind: "line";
  paths: Pt[][];
  color: RGB;
  alpha: number;
  width: number;
  dash: "solid" | "dashed" | "dotted";
  fallbackFor?: string;
  /** Some vertices carry their own color (`Pt.c`), blended along each segment. */
  colored?: boolean;
};
export type FillLayer = {
  kind: "fill";
  triangles: Float32Array | Float64Array;
  color: RGB;
  alpha: number;
  /** Drawn only until the shader fill of this graph id is ready. */
  fallbackFor?: string;
};
export type PointLayer = {
  kind: "point";
  points: Pt[];
  color: RGB;
  alpha: number;
  size: number;
  open: boolean;
  /** Mark drawn at each point; `open` alone means an open circle. */
  shape?: import("../state/model").PointShape;
  /** A halo in the background color around each mark. */
  outline?: boolean;
  /** Some points carry their own color (`Pt.c`). */
  colored?: boolean;
};
export type PeriodicLayer = {
  kind: "periodic";
  axis: "x" | "y";
  offset: number;
  spacing: number;
  color: RGB;
  alpha: number;
  width: number;
  dash: LineLayer["dash"];
};
export type ImplicitLayer = {
  kind: "implicit";
  /** Centered zero-set program (stroke pass) or non-centered boolean predicate (fill pass). */
  shader: ShaderProgram;
  color: RGB;
  alpha: number;
  width: number;
  /** "stroke" (default) draws the zero set; "fill" shades where the predicate holds. */
  pass?: "stroke" | "fill";
  /** Stroke pass only: non-centered restriction program; fragments where it is not `ok && v != 0` are dropped. */
  mask?: ShaderProgram;
  /** Stroke pass only: polar field with a cut across the negative x axis. */
  polar?: boolean;
  /** World rectangles [x_min, x_max, y_min, y_max] holding every pixel the stroke can reach inside
   * `tilesBounds`; the layer is drawn nowhere else there. Outside `tilesBounds` nothing is known. */
  tiles?: [number, number, number, number][];
  tilesBounds?: { x_min: number; x_max: number; y_min: number; y_max: number };
};
export type Layer = (
  | LineLayer
  | FillLayer
  | PointLayer
  | PeriodicLayer
  | ImplicitLayer
) & { id: string };

export type Transform = {
  cx: number;
  cy: number;
  sx: number;
  sy: number;
  width: number;
  height: number;
  dpr: number;
};
