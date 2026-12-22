import { readDecimalComma, rowSource } from "../engine/document";
import { SLIDER_SWEEP_SECONDS } from "../state/playback";
import type { Camera3D, Color, ExpressionRow, GraphSettings, Row, View2D } from "../state/model";

/** The reverse of `desmos.ts`: a Locus graph as the JSON of Desmos' `Calc.getState()`, for the part
 *  the two share. It has not been checked against desmos.com itself; the importer in this repo is the
 *  only reader it has been tested with. */

const HEX: Record<string, string> = {
  oxblood: "#c74440", prussian: "#2d70b3", forest: "#388c46", plum: "#6042a6", ochre: "#fa7e19", ink: "#000000",
};
const color = (c: Color) => (c.startsWith("#") ? c.toLowerCase() : HEX[c] ?? "#000000");
const STYLE = { solid: "SOLID", dashed: "DASHED", dotted: "DOTTED" } as const;
const MODES = { loop: "LOOP_FORWARD", bounce: "LOOP_FORWARD_REVERSE", once: "PLAY_ONCE", forever: "PLAY_INDEFINITELY" } as const;
/** Desmos' own spelling of Locus' label anchors. */
const ORIENT = (a: string) => a.replace("-", "_").toUpperCase();

export type DesmosExport = {
  state: Record<string, unknown>;
  /** What the file cannot carry, as short sentences, for the person to see. */
  dropped: string[];
};

type Input = { rows: Row[]; settings: GraphSettings; view?: View2D; mode?: "2d" | "3d"; camera?: Camera3D };

/** Desmos' 3D camera: a rotation whose first column is minus the look direction (see `desmosCamera`). */
function rotation({ azimuth, elevation }: Camera3D): number[] {
  const d = [Math.cos(elevation) * Math.cos(azimuth), Math.cos(elevation) * Math.sin(azimuth), Math.sin(elevation)];
  const a = [-d[0], -d[1], -d[2]];
  // Any right-handed completion of the first column will do: the importer reads only that column.
  let b = [-a[1], a[0], 0];
  const len = Math.hypot(b[0], b[1]);
  b = len > 1e-9 ? b.map(v => v / len) : [0, 1, 0];
  const c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  return [a[0], b[0], c[0], a[1], b[1], c[1], a[2], b[2], c[2]];
}

export function toDesmos({ rows, settings: s, view, mode = "2d", camera }: Input): DesmosExport {
  const lost = new Map<string, { count: number; why?: string }>();
  const drop = (what: string, why?: string) => lost.set(what, { count: (lost.get(what)?.count ?? 0) + 1, why });
  const ids = new Map<string, string>();
  const known = new Set(rows.map(r => r.id));
  let next = 1;
  // Desmos has no decimal comma, so what the graph reads as a decimal is written as one.
  const typed = (latex: string) => (s.decimalComma ? readDecimalComma(latex) : latex);
  for (const r of rows) ids.set(r.id, String(next++));
  const list: Record<string, unknown>[] = [];
  const at = (r: Row) => (r.folder && known.has(r.folder) ? { folderId: ids.get(r.folder) } : {});
  for (const r of rows) {
    const id = ids.get(r.id)!;
    if (r.kind === "folder" && r.folder && known.has(r.folder)) drop("nested folder", "kept, but Desmos folders do not nest");
    if (r.showWhen?.trim()) drop("show-when condition");
    if (r.kind === "folder") {
      list.push({ type: "folder", id, title: r.title, collapsed: r.collapsed, hidden: r.hidden });
    } else if (r.kind === "note") {
      list.push({ type: "text", id, text: r.text, ...at(r) });
    } else if (r.kind === "table") {
      list.push({
        type: "table", id, ...at(r), ...(r.hidden ? { hidden: true } : {}),
        columns: r.columns.map(c => ({ latex: c.latex, values: c.values.map(v => typed(v.trim())), color: color(c.color), hidden: c.hidden,
          ...(c.pointStyle ? { pointStyle: c.pointStyle.toUpperCase() } : {}), ...(c.pointSize ? { pointSize: String(c.pointSize * 2) } : {}) })),
      });
    } else if (r.kind === "image") {
      drop("picture");
    } else if (r.matrix) {
      drop("matrix grid", "Desmos has no matrix type");
    } else {
      list.push(expressionItem(r, typed(rowSource(r)), id, at(r)));
    }
  }
  const dropped = [...lost].map(([what, { count, why }]) => `${count} ${what}${count === 1 ? "" : "s"}${why ? ` (${why})` : ""}`);
  if (mode === "3d" && (s.perspective !== undefined || s.translucent || s.noLighting || s.richLighting)) dropped.push("3D lighting and perspective options");

  const log = (on: boolean | undefined, lo: number, hi: number) => on ? [10 ** lo, 10 ** hi] : [lo, hi];
  const [xmin, xmax] = view ? log(s.xLog, view.xMin, view.xMax) : [-10, 10];
  const [ymin, ymax] = view ? log(s.yLog, view.yMin, view.yMax) : [-7, 7];
  const graph: Record<string, unknown> = {
    viewport: { xmin, xmax, ymin, ymax },
    showGrid: s.grid, showXAxis: s.xAxis, showYAxis: s.yAxis,
    xAxisNumbers: s.axisNumbers && s.xAxisNumbers, yAxisNumbers: s.axisNumbers && s.yAxisNumbers,
    xAxisArrowMode: s.xAxisArrowMode ?? (s.arrows ? "BOTH" : "NONE"), yAxisArrowMode: s.yAxisArrowMode ?? (s.arrows ? "BOTH" : "NONE"),
    degreeMode: s.angleMode === "degrees", squareAxes: s.lockAspect, polarMode: s.polarGrid,
    restrictGridToFirstQuadrant: s.firstQuadrant, userLockedViewport: s.lockViewport, projectorMode: s.projector, complex: s.complex,
    xAxisLabel: s.xLabel, yAxisLabel: s.yLabel,
    ...(s.xTickStep.trim() ? { xAxisStep: s.xTickStep.trim() } : {}), ...(s.yTickStep.trim() ? { yAxisStep: s.yTickStep.trim() } : {}),
    ...(s.xLog ? { xAxisScale: "logarithmic" } : {}), ...(s.yLog ? { yAxisScale: "logarithmic" } : {}),
  };
  if (mode === "3d") {
    const cam = camera ?? { azimuth: -0.75, elevation: 0.5, zoom: 1 };
    const half = 5 / cam.zoom;
    graph.threeDMode = true;
    graph.worldRotation3D = rotation(cam);
    graph.viewport = { xmin: -half, xmax: half, ymin: -half, ymax: half, zmin: -half, zmax: half };
    delete graph.squareAxes;
  }
  const expressions: Record<string, unknown> = { list };
  if (s.ticker) expressions.ticker = { handlerLatex: s.ticker, minStepLatex: String(s.tickerInterval), open: true };
  return { state: { version: 11, randomSeed: "locus", graph, expressions }, dropped };
}

function expressionItem(r: ExpressionRow, latex: string, id: string, folder: object): Record<string, unknown> {
  const item: Record<string, unknown> = {
    type: "expression", id, latex, color: color(r.color), ...folder,
  };
  if (r.hidden) item.hidden = true;
  item.lineStyle = STYLE[r.lineStyle]; item.lineWidth = String(r.lineWidth); item.lineOpacity = String(r.opacity);
  if (r.slider) item.sliderBounds = { min: String(r.slider.min), max: String(r.slider.max), step: r.slider.step ? String(r.slider.step) : "" };
  // A slider left at the default bounds can still have its own way of playing.
  if (r.slider || r.playMode || r.playSpeed) {
    const speed = r.playSpeed && r.playSpeed > 0 ? r.playSpeed : 1;
    item.slider = {
      hardMin: !!r.slider, hardMax: !!r.slider, isPlaying: !!r.playing,
      loopMode: MODES[r.playMode ?? "loop"], animationPeriod: (1000 * SLIDER_SWEEP_SECONDS) / speed,
    };
  }
  if (r.domain) item.parametricDomain = { min: r.domain.min, max: r.domain.max };
  if (r.surfaceDomain) { item.parametricDomain3Du = { ...r.surfaceDomain.u }; item.parametricDomain3Dv = { ...r.surfaceDomain.v }; }
  if (r.pointStyle && r.pointStyle !== "point") item.pointStyle = r.pointStyle.toUpperCase();
  if (r.pointSize) item.pointSize = String(r.pointSize * 2);
  item.pointOpacity = String(r.pointOpacity ?? r.opacity);
  if (r.hidePoints) item.points = false;
  if (r.connectPoints) item.lines = true;
  if (r.hideLines) item.lines = false;
  if (r.fillOpacity !== undefined) { item.fillOpacity = String(r.fillOpacity); if (r.fillOpacity === 0) item.fill = false; }
  if (r.colorField) item.colorLatex = r.colorField;
  if (r.label) {
    item.showLabel = true; item.label = r.label === "({x}, {y})" ? "" : r.label;
    if (r.labelSize && r.labelSize !== 1) item.labelSize = String(r.labelSize);
    if (r.labelAnchor && r.labelAnchor !== "auto" && r.labelAnchor !== "above-right") item.labelOrientation = ORIENT(r.labelAnchor);
    if (r.labelAngle) item.labelAngle = String(r.labelAngle);
    if (r.labelNoOutline) item.suppressTextOutline = true;
    if (r.labelOnHover) item.labelOnHover = true;
  }
  if (r.click) item.clickableInfo = { enabled: true, latex: r.click };
  return item;
}
