import { evaluateExpression } from "../lib/expr";
import { SLIDER_SWEEP_SECONDS } from "../state/playback";
import { evaluateNumericInput } from "../engine/numbers";
import { imageSource, MAX_SIZE } from "./schema";
import { discretizationRows } from "./discretization";
import { DEFAULT_CAMERA, DEFAULT_SETTINGS, DEFAULT_SLIDER, DEFAULT_VIEW, LABEL_ANCHORS, isAxisArrowMode, POINT_SHAPES, expression, newId, validView, type Color, type ExpressionRow, type GraphSettings, type LabelAnchor, type Camera3D, type PlayMode, type PointShape, type Row, type View2D } from "../state/model";

/** Desmos' default palette, mapped to the nearest ink. */
const INK_FOR: Record<string, Color> = {
  "#c74440": "oxblood", "#2d70b3": "prussian", "#388c46": "forest", "#6042a6": "plum", "#fa7e19": "ochre", "#000000": "ink",
};
const color = (c: unknown): Color => {
  const hex = typeof c === "string" ? c.toLowerCase() : "";
  return INK_FOR[hex] ?? (/^#[0-9a-f]{6}$/.test(hex) ? (hex as Color) : "ink");
};
const style = (s: unknown) => (s === "DASHED" ? "dashed" : s === "DOTTED" ? "dotted" : "solid") as "solid" | "dashed" | "dotted";
const n = (v: unknown, fallback: number) => {
  if (!(typeof v === "number" || typeof v === "string") || (typeof v === "string" && !v.trim())) return fallback;
  const x = typeof v === "number" ? v : Number(v);
  return Number.isFinite(x) ? x : fallback;
};
const record = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);

const LOOP_MODES: Record<string, PlayMode> = { LOOP_FORWARD_REVERSE: "bounce", LOOP_FORWARD: "loop", PLAY_ONCE: "once", PLAY_INDEFINITELY: "forever" };
/** Desmos sliders default to a four-second sweep. */
const DESMOS_PERIOD = 4000;
const DESMOS_FILL = 0.4;
const domainOf = (d: Record<string, unknown> | undefined) =>
  ({ min: String(d?.min ?? "") || "0", max: String(d?.max ?? "") || "1" });
const LABEL_SIZES: Record<string, number> = { small: 0.75, medium: 1, large: 1.5 };

/** The mark and size of an expression's or a table column's points, where they differ from the defaults. */
function pointMark(item: Record<string, unknown>) {
  const out: { pointStyle?: PointShape; pointSize?: number } = {};
  const shape = typeof item.pointStyle === "string" ? item.pointStyle.toLowerCase() : "";
  if (shape !== "point" && POINT_SHAPES.includes(shape as PointShape)) out.pointStyle = shape as PointShape;
  // Desmos sizes points by diameter.
  const size = n(item.pointSize, NaN);
  if (size > 0) out.pointSize = Math.min(MAX_SIZE, size / 2);
  return out;
}

/** Point, label and playback options of a Desmos expression, where they differ from the defaults. */
function desmosStyle(item: Record<string, unknown>, slider: boolean): Partial<ExpressionRow> {
  const out: Partial<ExpressionRow> = pointMark(item);
  if (item.points === false) out.hidePoints = true;
  if (item.lines === true) out.connectPoints = true;
  const fill = n(item.fillOpacity, NaN);
  if (fill >= 0 && fill <= 1) out.fillOpacity = fill;
  // `fill: false` turns shading off; Desmos shades at 0.4 when it is on.
  if (item.fill === false) out.fillOpacity = 0;
  else if (item.fill === true && out.fillOpacity === undefined) out.fillOpacity = DESMOS_FILL;
  if (item.lines === false) out.hideLines = true;
  const pointOpacity = n(item.pointOpacity, NaN);
  if (Number.isFinite(pointOpacity)) out.pointOpacity = Math.max(0, Math.min(1, pointOpacity));
  if (pointOpacity === 0) out.hidePoints = true;
  // A color expression: one color, a list of colors (item by item), or a field in x, y, z.
  if (typeof item.colorLatex === "string" && item.colorLatex.trim()) out.colorField = item.colorLatex.trim();
  const u = record(item.parametricDomain3Du) ? item.parametricDomain3Du : undefined;
  const v = record(item.parametricDomain3Dv) ? item.parametricDomain3Dv : undefined;
  if (u || v) out.surfaceDomain = { u: domainOf(u), v: domainOf(v) };
  if (item.showLabel) {
    // An empty Desmos label shows the coordinates.
    out.label = typeof item.label === "string" && item.label.trim() ? item.label : "({x}, {y})";
    const labelSize = LABEL_SIZES[String(item.labelSize)] ?? n(item.labelSize, NaN);
    if (labelSize > 0 && labelSize !== 1) out.labelSize = Math.min(MAX_SIZE, labelSize);
    const anchor = String(item.labelOrientation ?? "").toLowerCase().replace(/_?auto_?/, "").replace("_", "-");
    if (anchor !== "above-right" && LABEL_ANCHORS.includes(anchor as (typeof LABEL_ANCHORS)[number])) out.labelAnchor = anchor as LabelAnchor;
    const angle = n(item.labelAngle, 0);
    if (angle) out.labelAngle = angle;
    if (item.suppressTextOutline) out.labelNoOutline = true;
    if (item.labelOnHover === true) out.labelOnHover = true;
  }
  const click = record(item.clickableInfo) ? item.clickableInfo : {};
  if (click.enabled === true && typeof click.latex === "string" && click.latex.trim()) out.click = click.latex;
  if (slider) {
    const s = record(item.slider) ? item.slider : {};
    // Desmos plays back and forth unless told otherwise.
    const loopMode = String(s.loopMode ?? item.loopMode ?? "LOOP_FORWARD_REVERSE");
    const mode = Object.hasOwn(LOOP_MODES, loopMode) ? LOOP_MODES[loopMode] : "bounce";
    if (mode !== "loop") out.playMode = mode;
    const period = n(s.animationPeriod ?? item.animationPeriod, DESMOS_PERIOD);
    if (period > 0) {
      const speed = (1000 * SLIDER_SWEEP_SECONDS) / period;
      if (Number.isFinite(speed) && speed !== 1) out.playSpeed = speed;
    }
  }
  return out;
}

type DesmosItem = Record<string, unknown> & { type?: string; id?: string; folderId?: string };

type Imported = { title: string; rows: Row[]; settings: GraphSettings; view?: View2D; mode: "2d" | "3d"; camera: Camera3D;
  /** What was left out, as short phrases with their counts, for the person to see. */ skipped: string[];
  /** How many items became rows; with none, `rows` is one blank expression. */ kept: number };

/** Desmos 3D stores the camera as a rotation whose first column is the look direction. */
function desmosCamera(g: Record<string, unknown>): Camera3D {
  const m = Array.isArray(g.worldRotation3D) && g.worldRotation3D.length === 9 && g.worldRotation3D.every(Number.isFinite)
    ? (g.worldRotation3D as number[]) : null;
  const vp = record(g.viewport) ? g.viewport : {};
  const halves = [["xmin", "xmax"], ["ymin", "ymax"], ["zmin", "zmax"]]
    .map(([lo, hi]) => (n(vp[hi], NaN) - n(vp[lo], NaN)) / 2).filter((h) => h > 0 && Number.isFinite(h));
  const zoom = halves.length ? Math.min(50, Math.max(0.02, 5 / Math.max(...halves))) : DEFAULT_CAMERA.zoom;
  if (!m) return { ...DEFAULT_CAMERA, zoom };
  const [x, y, z] = [-m[0], -m[3], -m[6]];
  const norm = Math.hypot(x, y, z);
  if (!(norm > 0 && Number.isFinite(norm))) return { ...DEFAULT_CAMERA, zoom };
  return {
    azimuth: Math.atan2(y, x),
    elevation: Math.asin(Math.max(-1, Math.min(1, z / norm))),
    zoom,
  };
}

/** Desmos names geometry objects with `\token{id}`, an editor handle rather than a name
 *  anyone typed. Each becomes an ordinary name, `T_{oken<id>}`, wherever LaTeX appears. */
function untoken(value: unknown): unknown {
  if (typeof value === "string") return value.replace(/\\token\{([A-Za-z0-9]+)\}/g, "T_{oken$1}");
  if (Array.isArray(value)) return value.map(untoken);
  if (record(value)) return Object.fromEntries(Object.entries(value).map(([k, v]) => [k,
    ["text", "title", "label", "name", "image_url", "xAxisLabel", "yAxisLabel"].includes(k) ? v : untoken(v)]));
  return value;
}

/** Desmos Geometry keeps a construction's objects in a hidden folder of its own. */
const GEOMETRY_FOLDER = "**dcg_geo_folder**";

/** The Desmos product a graph comes from: the graphing calculator, 3D or Geometry. */
export type DesmosProduct = "calculator" | "3d" | "geometry";
const PRODUCTS: Record<string, DesmosProduct> = {
  calculator: "calculator", graphing: "calculator", "3d": "3d", "graphing-3d": "3d", geometry: "geometry", "geometry-calculator": "geometry",
};
const productOf = (name: unknown): DesmosProduct | undefined => typeof name === "string" ? PRODUCTS[name.toLowerCase()] : undefined;

/** Convert a Desmos `Calc.getState()` object from any of its products. Unknown item types are
 *  left out and listed in `skipped`. `product` is where the graph came from when the state itself does not say, as
 *  for a `desmos.com/3d/…` link. */
export function fromDesmos(state: unknown, title = "Imported graph", evaluatedBounds?: ReadonlyMap<string, number | null>, product?: DesmosProduct): Imported {
  state = untoken(state);
  const s = state as { graph?: Record<string, unknown>; expressions?: { list?: DesmosItem[]; ticker?: unknown } };
  const list = s?.expressions?.list;
  if (!Array.isArray(list)) throw new Error("That does not look like a Desmos graph state (no expressions list).");
  const nativeRows = discretizationRows(list.filter(record));
  if (nativeRows) return { title, rows: nativeRows, settings: { ...DEFAULT_SETTINGS }, mode: "3d", camera: DEFAULT_CAMERA, skipped: [], kept: nativeRows.length };
  const folderIds = new Map<string, string>();
  const folderRows = new Map<DesmosItem, string>();
  const rows: Row[] = [];
  const left = { pictures: 0, items: 0 };
  // A referenced folder need not precede its members in an exported state.
  for (const item of list) if (record(item) && item.type === "folder") {
    const id = newId();
    folderRows.set(item, id);
    if (!folderIds.has(String(item.id))) folderIds.set(String(item.id), id);
  }
  for (const item of list) {
    if (!record(item)) { left.items++; continue; }
    const folder = item.folderId ? folderIds.get(String(item.folderId)) : undefined;
    if (item.type === "folder") {
      const id = folderRows.get(item)!;
      // Geometry's own folder is hidden behind its construction panel in Desmos; here it is
      // an ordinary folder holding the construction.
      const title = item.id === GEOMETRY_FOLDER ? "Construction" : String(item.title ?? "Folder");
      rows.push({ id, kind: "folder", title, collapsed: !!item.collapsed, hidden: !!item.hidden });
    } else if (item.type === "text") {
      rows.push({ id: newId(), kind: "note", text: String(item.text ?? ""), folder });
    } else if (item.type === "table") {
      const columns = (Array.isArray(item.columns) ? item.columns : []).filter(record).map((c) => ({
        id: newId("c"), latex: String(c.latex ?? ""), values: (Array.isArray(c.values) ? c.values : []).map(v => v == null ? "" : String(v)),
        color: color(c.color), hidden: !!c.hidden,
        ...pointMark(c),
      }));
      rows.push({ id: newId(), kind: "table", columns, folder, hidden: !!item.hidden });
    } else if (item.type === "image") {
      const src = String(item.image_url ?? "");
      // Placement fields are LaTeX in Desmos too; an image without a usable picture is skipped.
      const latex = (v: unknown, fallback: string) => typeof v === "string" && v.trim() ? v : typeof v === "number" ? String(v) : fallback;
      if (imageSource(src)) rows.push({
        id: newId(), kind: "image", src, name: String(item.name ?? "Image"), folder,
        center: latex(item.center, "\\left(0,0\\right)"), width: latex(item.width, "10"), height: latex(item.height, "10"),
        angle: latex(item.angle, "0"), opacity: latex(item.opacity, "1"), hidden: !!item.hidden,
        ...(item.foreground ? { foreground: true } : {}),
      });
      else left.pictures++;
    } else if (item.type === "expression" || item.type === undefined) {
      const latex = String(item.latex ?? "");
      // Desmos treats a leading `#` as a comment, often used to keep alternative formulas.
      if (latex.trimStart().startsWith("#")) {
        rows.push({ id: newId(), kind: "note", text: latex, folder });
        continue;
      }
      const bounds = sliderBounds(item);
      const domain = (record(item.parametricDomain) ? item.parametricDomain : record(item.polarDomain) ? item.polarDomain : undefined) as Record<string, unknown> | undefined;
      const bound = (v: unknown, fallback: number) => {
        if (typeof v === "number") return Number.isFinite(v) ? v : fallback;
        if (typeof v !== "string") return fallback;
        if (evaluatedBounds?.has(v)) return evaluatedBounds.get(v) ?? fallback;
        return evaluateExpression(v) ?? fallback;
      };
      const min = bound(bounds?.min, DEFAULT_SLIDER.min), max = bound(bounds?.max, DEFAULT_SLIDER.max);
      const validRange = min < max && Number.isFinite(max - min);
      rows.push({
        id: newId(), kind: "expression", latex, folder,
        color: color(item.color), hidden: !!item.hidden,
        lineStyle: style(item.lineStyle), lineWidth: Math.min(MAX_SIZE, Math.max(0.1, n(item.lineWidth, 2.5))), opacity: Math.min(1, Math.max(0, n(item.lineOpacity, 1))),
        slider: bounds ? { min: validRange ? min : DEFAULT_SLIDER.min, max: validRange ? max : DEFAULT_SLIDER.max, step: Math.max(0, bound(bounds.step, 0)) } : undefined,
        domain: domain ? { min: String(domain.min ?? "0") || "0", max: String(domain.max ?? "1") || "1" } : undefined,
        ...desmosStyle(item, !!bounds || record(item.slider)),
      });
    } else left.items++;
  }
  const g = record(s.graph) ? s.graph : {};
  const threeD = g.threeDMode === true || (productOf(g.product) ?? product) === "3d";
  const vp = record(g.viewport) ? g.viewport : {};
  const xLog = !threeD && g.xAxisScale === "logarithmic", yLog = !threeD && g.yAxisScale === "logarithmic";
  const bounds = (lo: unknown, hi: unknown, log: boolean, fallback: [number, number]) => {
    const [a, b] = [n(lo, NaN), n(hi, NaN)];
    if (!log) return [a, b];
    return a > 0 && a < b ? [Math.log10(a), Math.log10(b)] : fallback;
  };
  const [xMin, xMax] = bounds(vp.xmin, vp.xmax, xLog, [-1, 1]);
  const [yMin, yMax] = bounds(vp.ymin, vp.ymax, yLog, [-1, 1]);
  const viewport = { xMin, xMax, yMin, yMax };
  const logFallback = { ...DEFAULT_VIEW, ...(xLog ? { xMin: -1, xMax: 1 } : {}), ...(yLog ? { yMin: -1, yMax: 1 } : {}) };
  const view = validView(viewport) ? viewport : xLog || yLog ? logFallback : undefined;
  const settings: GraphSettings = {
    ...DEFAULT_SETTINGS, xLog, yLog,
    grid: g.showGrid !== false,
    axisNumbers: g.xAxisNumbers !== false || g.yAxisNumbers !== false,
    xAxisNumbers: g.xAxisNumbers !== false, yAxisNumbers: g.yAxisNumbers !== false,
    xAxisArrowMode: isAxisArrowMode(g.xAxisArrowMode) ? g.xAxisArrowMode : "NONE",
    yAxisArrowMode: isAxisArrowMode(g.yAxisArrowMode) ? g.yAxisArrowMode : "NONE",
    arrows: [g.xAxisArrowMode, g.yAxisArrowMode].some(mode => isAxisArrowMode(mode) && mode !== "NONE"),
    angleMode: g.degreeMode ? "degrees" : "radians",
    lockAspect: !!g.squareAxes || g.squareAxes === undefined,
    polarGrid: !!g.polarMode,
    xAxis: g.showXAxis !== false,
    yAxis: g.showYAxis !== false,
    firstQuadrant: !!g.restrictGridToFirstQuadrant,
    lockViewport: !!g.userLockedViewport,
    projector: !!g.projectorMode,
    xLabel: typeof g.xAxisLabel === "string" ? g.xAxisLabel : "", yLabel: typeof g.yAxisLabel === "string" ? g.yAxisLabel : "",
    xTickStep: n(g.xAxisStep, 0) > 0 ? String(g.xAxisStep) : "", yTickStep: n(g.yAxisStep, 0) > 0 ? String(g.yAxisStep) : "",
    complex: g.complex === true,
  };
  const ticker = s.expressions?.ticker;
  if (record(ticker) && typeof ticker.handlerLatex === "string") {
    settings.ticker = ticker.handlerLatex;
    settings.tickerInterval = Math.max(0, n(ticker.minStepLatex, 0));
  }
  return {
    title, rows: rows.length ? rows : [expression("", "oxblood")], settings,
    view: threeD ? undefined : view, mode: threeD ? "3d" : "2d", camera: threeD ? desmosCamera(g) : DEFAULT_CAMERA,
    kept: rows.length,
    skipped: [
      ...(left.pictures ? [`${left.pictures} ${left.pictures === 1 ? "picture" : "pictures"} without a usable address`] : []),
      ...(left.items ? [`${left.items} ${left.items === 1 ? "item" : "items"} of an unknown type`] : []),
    ],
  };
}

function sliderBounds(item: Record<string, unknown>) {
  if (record(item.sliderBounds)) return item.sliderBounds;
  const slider = item.slider;
  if (record(slider) && ["min", "max", "step"].some(key => key in slider)) return slider;
  return undefined;
}

async function importState(payload: unknown, signal?: AbortSignal, linked?: DesmosProduct) {
  const state = record(payload) ? payload.state ?? payload : payload;
  // A link's response names its product beside the state.
  const product = (record(payload) ? productOf(payload.product) : undefined) ?? linked;
  const title = record(payload) ? String(payload.title ?? "Imported graph") : "Imported graph";
  const expressions = record(state) && record(state.expressions) ? state.expressions.list : null;
  const graph = record(state) && record(state.graph) ? state.graph : {};
  const formulas = new Set<string>();
  if (Array.isArray(expressions)) for (const item of expressions) {
    if (!record(item)) continue;
    const bounds = sliderBounds(item);
    for (const value of [bounds?.min, bounds?.max, bounds?.step]) {
      if (typeof value === "string" && value.trim() && !Number.isFinite(Number(value))) formulas.add(value);
    }
  }
  const settings = { angleMode: graph.degreeMode ? "degrees" : "radians", complex: graph.complex === true } as const;
  const entries = await Promise.all([...formulas].map(async formula => [
    formula, await evaluateNumericInput(formula, settings, {}, signal),
  ] as const));
  signal?.throwIfAborted();
  const imported = fromDesmos(state, title, new Map(entries), product);
  // A blank graph in place of the current one would look like the import had worked.
  if (Array.isArray(expressions) && !expressions.length) throw new Error("That Desmos graph is empty, so there is nothing to import.");
  if (Array.isArray(expressions) && !imported.kept) throw new Error(`Locus cannot show anything in that Desmos graph: it holds only ${imported.skipped.join(" and ")}.`);
  return imported;
}

/** Accept pasted state JSON, a whole `{ state }` API response, or a link to a saved graph in
 *  the Desmos graphing calculator (`desmos.com/calculator/…`), 3D calculator (`desmos.com/3d/…`)
 *  or Geometry tool (`desmos.com/geometry/…`). Each product serves its graphs at its own path. */
export async function readDesmos(input: string, signal?: AbortSignal): Promise<Imported> {
  const text = input.trim();
  const url = /^(?:https?:\/\/)?(?:www\.)?desmos\.com\/(calculator|3d|geometry)\/([a-z0-9]+)(?:[/?#][^\s]*)?$/i.exec(text);
  if (url) {
    let response: Response;
    try {
      response = await fetch(`https://www.desmos.com/${url[1].toLowerCase()}/${url[2]}`, { headers: { Accept: "application/json" }, signal });
    } catch (e) {
      if (signal?.aborted) throw e;
      throw new Error("Desmos did not allow this page to fetch the graph. Open the graph, run Calc.getState() in the browser console, and paste the result here.");
    }
    if (!response.ok) throw new Error(response.status === 404
      ? "Desmos has no saved graph at that link. Check the link, or that the graph is shared."
      : `Desmos answered ${response.status} for that link.`);
    return importState(await response.json(), signal, productOf(url[1]));
  }
  let parsed: unknown;
  try { parsed = JSON.parse(text); } catch { throw new Error("Paste a link to a Desmos graph (desmos.com/calculator, /3d or /geometry), or the JSON from Calc.getState()."); }
  return importState(parsed, signal);
}
