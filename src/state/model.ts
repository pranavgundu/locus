import type { LineStyle } from "../lib/types";

/** Ink names map to theme-aware colors in `index.css`; imported graphs may carry raw hex. */
/** Shaded-region opacity when a row sets none; the row's line opacity does not scale it. */
export const DEFAULT_INEQUALITY_FILL = 0.22;
export const DEFAULT_POLYGON_FILL = 0.18;
export const INKS = ["prussian", "ochre", "forest", "oxblood", "plum", "ink"] as const;
export type Ink = (typeof INKS)[number];
/** What each ink is called in the interface. */
export const INK_NAMES: Record<Ink, string> = { prussian: "Blue", ochre: "Orange", forest: "Green", oxblood: "Red", plum: "Purple", ink: "Black" };
export type Color = Ink | `#${string}`;

export type SliderBounds = { min: number; max: number; step: number };
export const DEFAULT_SLIDER: SliderBounds = { min: -10, max: 10, step: 0 };
/** What a playing slider does at its maximum, as in Desmos: wrap to the minimum, turn back,
 *  stop, or keep counting past the maximum. */
export const PLAY_MODES = ["loop", "bounce", "once", "forever"] as const;
export type PlayMode = (typeof PLAY_MODES)[number];
/** Desmos' animation speed steps. */
export const PLAY_SPEEDS = [0.05, 0.1, 0.2, 0.35, 0.5, 0.75, 1, 1.5, 2, 3, 5, 10, 20] as const;
/** Desmos' point marks. */
export const POINT_SHAPES = ["point", "open", "cross", "square", "plus", "triangle", "diamond", "star"] as const;
export type PointShape = (typeof POINT_SHAPES)[number];
/** Where a label sits relative to its point; `auto` is above and to the right. */
export const LABEL_ANCHORS = ["above-left", "above", "above-right", "left", "center", "right", "below-left", "below", "below-right"] as const;
export type LabelAnchor = (typeof LABEL_ANCHORS)[number] | "auto";
/** LaTeX bounds on a parametric curve's parameter, as in Desmos' `parametricDomain`. */
export type ParametricDomain = { min: string; max: string };
export const DEFAULT_DOMAIN: ParametricDomain = { min: "0", max: "1" };

/** A matrix typed into a grid of cells. `cells` hold what was typed (`1/2`, `a+1`); blanks mean 0. */
export type MatrixGrid = { rows: number; cols: number; cells: string[][] };
export const MAX_MATRIX_SIZE = 12;
export const newMatrix = (rows = 2, cols = 2): MatrixGrid => resizeMatrix({ rows: 0, cols: 0, cells: [] }, rows, cols);
/** Changes the dimensions, keeping every cell that still fits. */
export function resizeMatrix(m: MatrixGrid, rows: number, cols: number): MatrixGrid {
  const r = Math.max(1, Math.min(MAX_MATRIX_SIZE, Math.round(rows))), c = Math.max(1, Math.min(MAX_MATRIX_SIZE, Math.round(cols)));
  return { rows: r, cols: c, cells: Array.from({ length: r }, (_, i) => Array.from({ length: c }, (_, j) => m.cells[i]?.[j] ?? "")) };
}

const SIZED = /\\(left|right)(?![A-Za-z])\s*(\\[{}]|\\[A-Za-z]+|.)/g;
/**
 * The expression on either side of a grid typed mid-row (`\tan\left(` | `\right)`).
 * A `\left` whose `\right` is on the other side of the grid cannot stand alone in
 * an editor, so each half keeps its unpaired brackets as plain ones (`\tan(` | `)`).
 */
export function matrixHalves(before: string, after: string): [string, string] {
  const unpaired = (latex: string, opener: "left" | "right") => {
    const open: number[] = [], loose: number[] = [];
    for (const m of latex.matchAll(SIZED)) {
      if (m[1] === "left") open.push(m.index);
      else if (open.length) open.pop();
      else loose.push(m.index);
    }
    const strip = opener === "left" ? open : loose;
    const word = opener === "left" ? "\\left" : "\\right";
    return strip.reduceRight((s, i) => s.slice(0, i) + s.slice(i + word.length), latex);
  };
  return [unpaired(before, "left"), unpaired(after, "right")];
}

/**
 * The inverse of `matrixHalves`, for a grid that is taken away again: brackets left plain
 * because their partners were across the grid are pairs again (`\tan(` | `)` → `\tan\left(` | `\right)`).
 */
export function joinHalves(before: string, after: string): [string, string] {
  const loose = (latex: string, opener: boolean) => {
    const open: number[] = [], closers: number[] = [];
    for (const m of latex.matchAll(/(\\(?:left|right)(?![A-Za-z])\s*)?(\\[{}]|\\[A-Za-z]+|[()[\]])/g)) {
      if (m[1]) continue;
      if (/^(?:\(|\[|\\\{)$/.test(m[2])) open.push(m.index);
      else if (/^(?:\)|\]|\\\})$/.test(m[2])) { if (open.length) open.pop(); else closers.push(m.index); }
    }
    return opener ? open : closers;
  };
  const opens = loose(before, true), closes = loose(after, false);
  const pairs = Math.min(opens.length, closes.length);
  const size = (latex: string, at: number[], word: string) => at.reduceRight((s, i) => s.slice(0, i) + word + s.slice(i), latex);
  return [size(before, opens.slice(opens.length - pairs), "\\left"), size(after, closes.slice(0, pairs), "\\right")];
}

/** What a `~` row remembers about how it was made, so the panel can switch models and keep names stable. */
type RegressionMeta = {
  /** Template the latex was generated from; absent once the row is a custom regression. */
  template?: string;
  /** Suffix `k` of the generated parameters (`a_{k}`, `b_{k}`, ...). */
  index?: number;
  /** Table column headers the template was built from. */
  x?: string;
  y?: string;
  logMode?: boolean;
  /** Residual list name, e.g. `e_1`. Assigned once so other rows' edits never rename it. */
  residualVariable?: string;
  /** Id of the `(x, e_k)` point row that plots the residuals. */
  residualsRow?: string;
};

type Base = {
  id: string;
  folder?: string;
  /** A condition, such as `a>2`: while it is false (or 0, or undefined) the row draws nothing,
   *  and a folder's condition applies to everything inside it. Blank or absent always draws. */
  showWhen?: string;
};
export type ExpressionRow = Base & {
  kind: "expression";
  latex: string;
  /** In 3D, a curve in x and y is drawn as the surface through it for every z (Desmos's
   *  "Extend to 3D"). Has no effect in 2D or once the row mentions z. */
  extend3d?: boolean;
  color: Color;
  hidden: boolean;
  lineStyle: LineStyle;
  lineWidth: number;
  opacity: number;
  slider?: SliderBounds;
  playing?: boolean;
  /** A definition like `c=3e8` kept as a constant instead of a slider. */
  noSlider?: boolean;
  /** Point label template: `{x}`, `{y}`, `{n}`, with `{x:.2f}` precision; `${expr}` interpolates any value. */
  label?: string;
  /** Bounds for `(x(t), y(t))`; absent means the engine's default `0≤t≤1`. */
  domain?: ParametricDomain;
  /** A grid of cells that follows `latex` (typically `A=`); together they form `A=matrix(...)`. */
  matrix?: MatrixGrid;
  /** What follows the grid (`)` in `\tan(` grid `)`); absent means nothing. */
  matrixAfter?: string;
  regression?: RegressionMeta;
  /** Colors the graph by position: an expression in x, y, z that returns a color, such as `C` after `C=rgb(x,y,z)`. */
  colorField?: string;
  /** Number of contour lines drawn on a 3D surface; absent or 0 means none. */
  contours?: number;
  /** Number of vertical cross-sections (x = c and y = c) drawn on a 3D surface in each direction; absent or 0 means none. */
  verticalContours?: number;
  /** Makes a point clickable: an action name (`I`) or an action (`a->a+2`) to run when it is clicked. */
  click?: string;
  /** Slider animation: a speed multiplier (1 by default) and what happens at the maximum. */
  playSpeed?: number;
  playMode?: PlayMode;
  /** Point marks: shape, radius in CSS pixels (from the line thickness by default), and a
   *  halo in the background color. */
  pointStyle?: PointShape;
  pointSize?: number;
  /** Imported point opacity when it differs from the row's line opacity. */
  pointOpacity?: number;
  pointOutline?: boolean;
  /** Point lists: leave out the marks, and/or join the points in order with a line. */
  hidePoints?: boolean;
  connectPoints?: boolean;
  /** Point labels: size multiplier, angle in degrees counterclockwise, anchor, no halo, and
   *  shown only while the pointer is on the point. */
  labelSize?: number;
  labelAngle?: number;
  labelAnchor?: LabelAnchor;
  labelNoOutline?: boolean;
  labelOnHover?: boolean;
  /** Opacity of shaded regions (inequalities, polygons). Independent of the line opacity: the default is DEFAULT_INEQUALITY_FILL (DEFAULT_POLYGON_FILL for polygons). */
  fillOpacity?: number;
  /** Leave out the strokes (curves, outlines) and keep fills and point marks. */
  hideLines?: boolean;
  /** Bounds of a surface `(x(u,v), y(u,v), z(u,v))`; absent means 0≤u≤1, 0≤v≤1. */
  surfaceDomain?: { u: ParametricDomain; v: ParametricDomain };
};
export type NoteRow = Base & { kind: "note"; text: string };
export type FolderRow = Base & { kind: "folder"; title: string; collapsed: boolean; hidden: boolean };
export type TableColumn = { id: string; latex: string; values: string[]; color: Color; hidden: boolean;
  /** Point mark and radius, as on `ExpressionRow`. */
  pointStyle?: PointShape; pointSize?: number };
export type TableRow = Base & {
  kind: "table";
  columns: TableColumn[];
  hidden?: boolean;
  /** Points can be dragged on the graph, editing their cells. */
  drag?: boolean;
};
/** A picture placed on the graph, as in Desmos. Placement fields are LaTeX expressions, so
 *  they can follow sliders: the center point, width and height in graph units (negative
 *  mirrors), the angle (counterclockwise, in the graph's angle mode) and the opacity. */
export type ImageRow = Base & {
  kind: "image";
  /** A `data:` URL, or a web address from an imported graph. */
  src: string;
  name: string;
  center: string;
  width: string;
  height: string;
  angle: string;
  opacity: string;
  hidden: boolean;
  /** Drawn over the curves instead of under them. */
  foreground?: boolean;
};
export const IMAGE_FIELDS = ["center", "width", "height", "angle", "opacity"] as const;
export type ImageField = (typeof IMAGE_FIELDS)[number];
export type Row = ExpressionRow | NoteRow | FolderRow | TableRow | ImageRow;

/*
 * Folders nest. A row's `folder` is the folder it sits in directly, and a folder's own `folder`
 * is the folder around it. In the row list a folder header comes first and everything inside
 * it, at any depth, follows it as one unbroken block.
 */

/** The folders around a row, innermost first. A damaged save that loops stops at the loop. */
export function folderPath(rows: Row[] | Map<string, Row>, row: Row): string[] {
  const byId = rows instanceof Map ? rows : new Map(rows.map((r) => [r.id, r]));
  const path: string[] = [];
  for (let id = row.folder; id && !path.includes(id) && id !== row.id; id = byId.get(id)?.folder) path.push(id);
  return path;
}

/** The ids of a row and, if it is a folder, of everything inside it. */
export function subtreeIds(rows: Row[], ids: Iterable<string>): Set<string> {
  const out = new Set(ids);
  // Members follow their folders, but a fixpoint does not depend on it.
  for (let grew = true; grew;) {
    grew = false;
    for (const r of rows) if (r.folder && out.has(r.folder) && !out.has(r.id)) { out.add(r.id); grew = true; }
  }
  return out;
}

/** Folders whose contents do not draw: hidden themselves or inside a hidden folder. */
export function hiddenFolderIds(rows: Row[]): Set<string> {
  const inside = subtreeIds(rows, rows.flatMap((r) => (r.kind === "folder" && r.hidden ? [r.id] : [])));
  return new Set(rows.flatMap((r) => (r.kind === "folder" && inside.has(r.id) ? [r.id] : [])));
}

/** The last row of a row's block: the row itself, or a folder's last row at any depth. */
export function blockEnd(rows: Row[], id: string): string {
  const inside = subtreeIds(rows, [id]);
  return rows.findLast((r) => inside.has(r.id))?.id ?? id;
}

const AXIS_ARROW_MODES = ["NONE", "POSITIVE", "NEGATIVE", "BOTH"] as const;
type AxisArrowMode = (typeof AXIS_ARROW_MODES)[number];
export function isAxisArrowMode(value: unknown): value is AxisArrowMode {
  return typeof value === "string" && AXIS_ARROW_MODES.includes(value as AxisArrowMode);
}

export type GraphSettings = {
  grid: boolean;
  minorGrid: boolean;
  axisNumbers: boolean;
  arrows: boolean;
  xAxisNumbers: boolean;
  yAxisNumbers: boolean;
  xAxisArrowMode?: AxisArrowMode;
  yAxisArrowMode?: AxisArrowMode;
  lockAspect: boolean;
  angleMode: "radians" | "degrees";
  decimals: number;
  fractions: boolean;
  sciAbove: number;
  /** Target pixels between major gridlines; larger means fewer, sparser ticks. */
  gridSpacing: number;
  /** Typed major tick step per axis (`2`, `pi/2`); blank is automatic. */
  xTickStep: string;
  yTickStep: string;
  xLabel: string;
  yLabel: string;
  complex: boolean;
  /** Circles and rays about the origin instead of a square grid. */
  polarGrid: boolean;
  /** Logarithmic axes (2D). The view then holds log₁₀ of the bounds along that axis; see
   *  `graph/axes.ts`. Optional so older saves load unchanged. */
  xLog?: boolean;
  yLog?: boolean;
  /** Read a lone `3,14` as 3.14 and write results with a decimal comma (lists and points then use `;`). */
  decimalComma?: boolean;
  /** Draw each axis with its numbers. */
  xAxis: boolean;
  yAxis: boolean;
  /** Grid, axes and numbers only where x ≥ 0 and y ≥ 0. */
  firstQuadrant: boolean;
  /** Panning and zooming leave the view alone; bounds can still be typed. */
  lockViewport: boolean;
  /** Thicker lines and larger text, for showing on a projector. */
  projector: boolean;
  /** The graph's ticker, as in Desmos: an action (LaTeX, `a\\to a+1`) run repeatedly while it
   *  plays, at most once per `tickerInterval` ms. `null` means the graph has no ticker. */
  ticker: string | null;
  tickerInterval: number;
  /** 3D view options, as in Desmos 3D's graph settings. All are optional so older saves load
   *  unchanged; a missing value means the default. */
  /** How strong the perspective is, from 0 (orthographic) to 1. Default `DEFAULT_PERSPECTIVE`. */
  perspective?: number;
  /** Surfaces are see-through, so their insides and intersections show. */
  translucent?: boolean;
  /** No light: surfaces are drawn in flat color. */
  noLighting?: boolean;
  /** A denser edge where a surface turns away from the viewer, and a lighter far side, so shapes read as solids. */
  richLighting?: boolean;
  /** Dragging does not turn the cube. */
  noRotation?: boolean;
  /** Wheel, pinch and the zoom buttons leave the cube's range alone. */
  noZoom?: boolean;
  /** No axes, grid, ticks or numbers inside the cube (the box stays). */
  noAxes3d?: boolean;
  /** No x, y and z names at the ends of the axes. */
  noAxisNames?: boolean;
};

/** The perspective a new 3D graph opens with, on the 0 (orthographic) to 1 scale. */
export const DEFAULT_PERSPECTIVE = 0.5;

/** World-space window. `lockAspect` keeps units square when the canvas resizes. */
export type View2D = { xMin: number; xMax: number; yMin: number; yMax: number };
/** Finite endpoints can still produce an infinite span. */
export function validView(value: unknown): value is View2D {
  if (typeof value !== "object" || value === null) return false;
  const { xMin, xMax, yMin, yMax } = value as Partial<View2D>;
  if (![xMin, xMax, yMin, yMax].every(v => typeof v === "number" && Number.isFinite(v))) return false;
  const xSpan = xMax! - xMin!, ySpan = yMax! - yMin!;
  // Sampling extends both ends by a quarter span. The padded window and
  // its span must still be representable by the engine.
  const fits = (lo: number, hi: number, span: number) =>
    span > 0 && Number.isFinite((hi + span / 4) - (lo - span / 4));
  return fits(xMin!, xMax!, xSpan) && fits(yMin!, yMax!, ySpan);
}
/** `spin` is a turn in progress, in radians per millisecond about the z axis, saved with the graph; absent means still. */
export type Camera3D = { azimuth: number; elevation: number; zoom: number; spin?: number };
/** The fastest saved spin accepted (radians per millisecond), so a corrupt value cannot blur the cube. */
export const MAX_SPIN = 0.01;

export const DEFAULT_SETTINGS: GraphSettings = {
  grid: true, minorGrid: true, axisNumbers: true, arrows: false, xAxisNumbers: true, yAxisNumbers: true, lockAspect: true,
  angleMode: "radians", decimals: 4, fractions: true, sciAbove: 6, gridSpacing: 90, xTickStep: "", yTickStep: "",
  xLabel: "", yLabel: "", complex: false,
  polarGrid: false, xAxis: true, yAxis: true, firstQuadrant: false, lockViewport: false, projector: false,
  ticker: null, tickerInterval: 0,
};
/** Projector mode scales line widths, point sizes and grid text by this much. */
export const PROJECTOR_SCALE = 1.6;
export const GRID_SPACING = { min: 30, max: 300 };
export const DEFAULT_VIEW: View2D = { xMin: -10, xMax: 10, yMin: -7, yMax: 7 };
export const DEFAULT_CAMERA: Camera3D = { azimuth: -0.75, elevation: 0.5, zoom: 1 };

let counter = 0;
export const newId = (prefix = "r") => `${prefix}${Date.now().toString(36)}${(counter++).toString(36)}`;

// Ink names are stored in saved graphs, so they keep their original names; the theme
// maps them to blue, orange, green, red, purple and black, the usual order in paper figures.
const CYCLE: Ink[] = ["prussian", "ochre", "forest", "oxblood", "plum", "ink"];
export const nextInk = (rows: Row[]): Ink => CYCLE[rows.filter((r) => r.kind !== "note" && r.kind !== "folder").length % CYCLE.length];

/** A new image 10 units wide at the origin, keeping the picture's aspect ratio (height / width). */
export const newImage = (src: string, name: string, aspect: number): ImageRow => ({
  id: newId(), kind: "image", src, name, center: "\\left(0,0\\right)", width: "10",
  height: String(Math.round(10 * (Number.isFinite(aspect) && aspect > 0 ? aspect : 1) * 1000) / 1000),
  angle: "0", opacity: "1", hidden: false,
});

export const expression = (latex: string, color: Color, extra: Partial<ExpressionRow> = {}): ExpressionRow => ({
  id: newId(), kind: "expression", latex, color, hidden: false, lineStyle: "solid", lineWidth: 2.5, opacity: 1, ...extra,
});

/** Field IDs distinguish the editors on either side of a matrix. */
export const afterField = (id: string) => `${id}:after`;
export const fieldRowId = (id: string) => id.endsWith(":after") ? id.slice(0, -6) : id;

/** The smallest view with square units that contains `v` on a `width`×`height` canvas, centred on it. */
/** Square units only make sense when both axes measure the same way (see graph/axes.ts). */
export const squareUnits = (s: Pick<GraphSettings, "lockAspect" | "xLog" | "yLog">) => s.lockAspect && !s.xLog === !s.yLog;

export function containAspect(v: View2D, width: number, height: number): View2D {
  if (!(width > 0 && height > 0)) return v;
  const w = v.xMax - v.xMin, h = v.yMax - v.yMin;
  const unitsPerPixel = Math.max(w / width, h / height);
  const cx = (v.xMin + v.xMax) / 2, cy = (v.yMin + v.yMax) / 2;
  const hw = (unitsPerPixel * width) / 2, hh = (unitsPerPixel * height) / 2;
  return { xMin: cx - hw, xMax: cx + hw, yMin: cy - hh, yMax: cy + hh };
}
