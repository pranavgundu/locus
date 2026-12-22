/** `c` is the vertex color from a row's color field, as r, g, b in 0..1. */
export type VertexColor = [number, number, number, number?];
export type Pt = { x: number; y: number; c?: VertexColor };
export type Pt3 = { x: number; y: number; z: number; c?: VertexColor };
export type Triangle = [Pt, Pt, Pt];
export type LineStyle = "solid" | "dashed" | "dotted";
type PointStyle = "filled" | "open" | "cross";

/** ±∞ arrives as the strings "Infinity" and "-Infinity"; JSON has no infinity. */
export type ExtendedReal = number | "Infinity" | "-Infinity";
export const extendedReal = (n: ExtendedReal): number =>
  n === "Infinity" ? Infinity : n === "-Infinity" ? -Infinity : n;

export type Value =
  | { type: "number"; value: ExtendedReal }
  | { type: "bool"; value: boolean }
  | { type: "undefined" }
  | { type: "complex"; value: [number, number] }
  | { type: "list"; value: Value[] }
  | { type: "point"; value: [number, number] }
  | { type: "point3"; value: [number, number, number] }
  | { type: "matrix"; value: number[][] }
  | { type: "color"; value: { r: number; g: number; b: number; a: number } }
  | { type: string; value?: unknown };

export type Regression = {
  /** A parameter the solver could not represent comes back as null. */
  parameters: { name: string; value: number | null }[];
  r_squared: number;
  rmse: number;
  sample_count: number;
  converged: boolean;
  residuals?: (number | null)[];
  residual_variable?: string;
  is_linear?: boolean;
  /** Pearson r, only for `y ~ m x + b` style fits. */
  correlation_r?: number | null;
  /** LaTeX of the fitted model in `x`, for exporting to a new row. */
  export_source?: string | null;
  input_variable?: string | null;
  /** Standard errors, p-values and 95% intervals; absent for exact or degenerate fits. */
  diagnostics?: RegressionDiagnostics | null;
};

export type RegressionDiagnostics = {
  dof: number;
  residual_se: number;
  adjusted_r_squared: number;
  level: number;
  parameters: { name: string; value: number; std_error: number; t: number; p_value: number; ci_lower: number; ci_upper: number }[];
};

type DataPlot =
  | { kind: "histogram"; geometry: { bars: { lower: number; upper: number; height: number }[] } }
  | { kind: "dot_plot"; geometry: { stacks: { x: number; count: number }[]; bin_width: number } }
  | {
      kind: "box_plot";
      geometry: {
        box_plot: {
          min: number;
          q1: number;
          median: number;
          q3: number;
          max: number;
          lower_fence: number;
          upper_fence: number;
          y: number;
          box_height: number;
          outliers: number[];
        };
      };
    };

type ShaderProgram = import("../graph/shaders").ShaderProgram;
/** GPU-drawn implicit graph. `mask` (restrictions) and `polar` are additive and optional. */
export type ImplicitShader =
  | {
      kind: "expression";
      program: ShaderProgram;
      /** Non-centered boolean program; a fragment is kept only where `ok && v != 0`. */
      mask?: ShaderProgram | null;
      /** The field jumps across the negative x axis (principal polar angle): no root across that seam. */
      polar?: boolean;
    }
  | {
      kind: "fill";
      /** Non-centered boolean program: inside iff `ok && v != 0`. */
      predicate: ShaderProgram;
      /** Centered zero-set programs stroked over the fill; absent style uses the graph's boundary_style. */
      boundaries?: { program: ShaderProgram; style?: "solid" | "dashed" | null; mask?: ShaderProgram | null }[];
    };

export type GraphOutput = {
  id: string;
  segments: Pt[][];
  points: Pt[];
  contours: Pt[][];
  implicit_shader?: ImplicitShader | null;
  /** World rectangles outside which the expression shader draws nothing (absent: draw the whole view). */
  shader_tiles?: [number, number, number, number][];
  /** Why a graph the GPU was offered was drawn on the CPU (follows "drawn on the CPU because"). */
  shader_note?: string | null;
  periodic_lines?: { axis: "x" | "y"; offset: number; spacing: number }[];
  inequality_mesh: Triangle[];
  connected_paths: { points: Pt[]; style: LineStyle; show_points: boolean; closed: boolean }[];
  point_list_join?: boolean;
  polygons: { vertices: Pt[] }[];
  polygon_mesh: Triangle[];
  boundary_style: "solid" | "dashed" | "mixed" | null;
  styled_contours: { points: Pt[]; style: "solid" | "dashed" | "mixed" }[];
  data_plot: DataPlot | null;
  space_segments?: Pt3[][];
  points3d?: Pt3[];
  field_segments?: { start: Pt; end: Pt; magnitude: number }[];
  connected_paths3d?: { points: Pt3[]; style: LineStyle; show_points: boolean; closed: boolean }[];
  /** The engine's triangles. Replaced by `surface_mesh` as results arrive (see `compactSurfaces`). */
  surface_triangles?: { vertices: [Pt3, Pt3, Pt3]; normals?: [Pt3, Pt3, Pt3] | null; colors?: [{ r: number; g: number; b: number; a: number }, { r: number; g: number; b: number; a: number }, { r: number; g: number; b: number; a: number }] | null }[];
  surface_mesh?: import("../engine/mesh").SurfaceMesh;
  /** Colors from the row's color field, parallel to the geometry; `r < 0` marks a vertex without one. */
  vertex_colors?: {
    segments: VertexColor[][]; contours: VertexColor[][]; styled_contours: VertexColor[][]; connected_paths: VertexColor[][];
    points: VertexColor[]; space_segments: VertexColor[][]; connected_paths3d: VertexColor[][]; points3d: VertexColor[];
    polygons?: VertexColor[][]; polygon_mesh?: VertexColor[]; inequality_mesh?: VertexColor[];
  } | null;
  /** Per-triangle colors of the filled meshes, kept after `vertex_colors` is spent. */
  polygon_mesh_colors?: VertexColor[];
  polygon_colors?: VertexColor[][];
  inequality_mesh_colors?: VertexColor[];
  /** One color for the whole row, from a color field that does not vary. */
  color?: VertexColor | null;
  quality?: "complete" | "partial";
};

export type SceneRow = {
  id: string;
  value: Value | null;
  error: string | null;
  regression?: Regression;
  graph: GraphOutput | null;
  missing: string[];
  /** Defines a function through the real and imaginary parts of its argument. */
  complex_function?: boolean;
  /** Free parameter of a parametric curve row (`t` in `(cos t, sin t)`). */
  parameter?: string;
  /** Text for each point of a row whose label interpolates `${expr}`. */
  labels?: { x: number; y: number; z?: number; text: string }[];
  /** Cells of a table column that have an error and count as empty. Read through `tableProblems` (engine/document.ts). */
  cells?: { index: number; error: string }[];
};

export type Slider = { min: number; max: number; step: number; playing: boolean; mode: "loop" | "bounce"; speed: number; direction: 1 | -1 };

export type Item = {
  id: string;
  kind: "expression" | "note";
  latex: string;
  color: string;
  hidden: boolean;
  lineStyle: LineStyle;
  lineWidth: number;
  fillOpacity: number;
  pointStyle: PointStyle;
  pointSize: number;
  slider?: Slider;
  sliderDisabled?: boolean;
  sliderPair?: string;
  pointLabel?: string;
  pointLabelsVisible?: boolean;
};

export type Settings = {
  grid: boolean;
  minorGrid: boolean;
  axisNumbers: boolean;
  xAxis: boolean;
  yAxis: boolean;
  arrows: boolean;
  xLabel: string;
  yLabel: string;
  angleMode: "radians" | "degrees";
  complexMode: boolean;
  projector: boolean;
  trace: boolean;
  piAxis: boolean;
  xScale: AxisScale;
  yScale: AxisScale;
  symlogConstant: number;
  powerExponent: number;
  xTickStep: number;
  yTickStep: number;
  pointPrecision: number;
  cameraAzimuth: number;
  cameraElevation: number;
};

type AxisScale = "linear" | "log" | "symlog" | "power";
export type View = { cx: number; cy: number; scale: number };
