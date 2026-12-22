import { IMAGE_FIELDS, INKS, LABEL_ANCHORS, MAX_MATRIX_SIZE, PLAY_MODES, POINT_SHAPES, DEFAULT_SETTINGS, DEFAULT_VIEW, DEFAULT_CAMERA, MAX_SPIN, isAxisArrowMode, newId, validView, type Camera3D, type GraphSettings, type Row, type View2D } from "../state/model";
import { MAX_CONTOURS } from "../graph/contours";

export type SavedGraph = { title: string; rows: Row[]; settings?: Partial<GraphSettings>; view: View2D; mode?: "2d" | "3d"; camera?: Camera3D };
const record = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const integer = (v: unknown, lo: number, hi: number): v is number => finite(v) && Number.isInteger(v) && v >= lo && v <= hi;
const text = (v: unknown): v is string => typeof v === "string";
const boolean = (v: unknown) => typeof v === "boolean";
const optional = (v: unknown, check: (v: unknown) => boolean) => v === undefined || check(v);
const color = (v: unknown) => text(v) && ((INKS as readonly string[]).includes(v) || /^#[a-f0-9]{6}$/i.test(v));

/** Images are embedded pictures or web addresses; never script or other URL schemes. */
export const imageSource = (src: string) => /^data:image\/(png|jpeg|avif|gif|webp|svg\+xml|bmp);/i.test(src) || /^https?:\/\//i.test(src);

const BOOL_KEYS = ["grid", "minorGrid", "axisNumbers", "arrows", "xAxisNumbers", "yAxisNumbers", "lockAspect", "fractions", "complex", "polarGrid", "xAxis", "yAxis", "firstQuadrant", "lockViewport", "projector", "xLog", "yLog", "decimalComma",
  "translucent", "noLighting", "richLighting", "noRotation", "noZoom", "noAxes3d", "noAxisNames"] as const;
/** A saved spin: a nonzero finite turn rate within `MAX_SPIN`. Anything else means no spin. */
const spinOf = (v: unknown): v is number => finite(v) && v !== 0 && Math.abs(v) <= MAX_SPIN;
const unit = (v: unknown): v is number => finite(v) && v >= 0 && v <= 1;
/** Largest line width, point size or label size (pixels) a saved graph may ask for; more only hangs the renderer. */
export const MAX_SIZE = 100;
const TEXT_KEYS = ["xLabel", "yLabel", "xTickStep", "yTickStep"] as const;

/** The settings of a document that may still be recovered, with every field defaulted. */
function sanitizeSettings(value: unknown): GraphSettings | null {
  if (!record(value)) return null;
  const out: GraphSettings = { ...DEFAULT_SETTINGS };
  const assign = (key: string, v: unknown) => { (out as unknown as Record<string, unknown>)[key] = v; };
  for (const key of BOOL_KEYS) if (boolean(value[key])) assign(key, value[key]);
  for (const key of TEXT_KEYS) if (text(value[key])) assign(key, value[key]);
  for (const key of ["xAxisArrowMode", "yAxisArrowMode"] as const) if (isAxisArrowMode(value[key])) assign(key, value[key]);
  if (value.angleMode === "radians" || value.angleMode === "degrees") out.angleMode = value.angleMode;
  if (integer(value.decimals, 0, 12)) out.decimals = value.decimals;
  if (integer(value.sciAbove, 2, 15)) out.sciAbove = value.sciAbove;
  if (integer(value.gridSpacing, 30, 300)) out.gridSpacing = value.gridSpacing;
  if (value.ticker === null || text(value.ticker)) out.ticker = value.ticker;
  if (finite(value.tickerInterval) && value.tickerInterval >= 0) out.tickerInterval = value.tickerInterval;
  if (unit(value.perspective)) out.perspective = value.perspective;
  return out;
}

/**
 * A save whose title and at least one row are sound: recover the document, so one bad field or row
 * cannot take the graph away. Bounds and settings fall back to their defaults, a row that cannot be
 * read is left out, and a folder that is missing or inside itself only frees its rows.
 */
export function recoverSavedGraph(value: unknown): SavedGraph | null {
  if (!record(value) || !text(value.title) || !Array.isArray(value.rows)) return null;
  const rows = repairRows(value.rows.filter(validRow));
  if (!rows.length) return null;
  const camera = value.camera;
  return {
    title: value.title,
    rows,
    settings: sanitizeSettings(value.settings) ?? DEFAULT_SETTINGS,
    view: validView(value.view) ? value.view : DEFAULT_VIEW,
    mode: value.mode === "3d" ? "3d" : "2d",
    camera: camera && record(camera) && finite(camera.azimuth) && finite(camera.elevation) && finite(camera.zoom) && camera.zoom > 0
      ? { azimuth: camera.azimuth, elevation: camera.elevation, zoom: camera.zoom, ...(spinOf(camera.spin) ? { spin: camera.spin } : {}) } : DEFAULT_CAMERA,
  };
}

/** A sound document as it is, or what can be recovered of a damaged one and how many rows it lost. */
export function readGraph(value: unknown): { graph: SavedGraph; skipped: number } | null {
  if (validSavedGraph(value)) return { graph: value, skipped: 0 };
  const graph = recoverSavedGraph(value);
  return graph && { graph, skipped: (value as { rows: unknown[] }).rows.length - graph.rows.length };
}

/** Rows with ids of their own, in folders that exist and do not contain themselves. */
function repairRows(rows: Row[]): Row[] {
  const seen = new Set<string>();
  const own = rows.map((r): Row => {
    const row = seen.has(r.id) ? { ...r, id: newId() } : r;
    seen.add(row.id);
    return row;
  });
  const folders = new Map(own.filter((r) => r.kind === "folder").map((r) => [r.id, r]));
  const free = (r: Row) => { const { folder: _, ...rest } = r; return rest as Row; };
  // One at a time, against the folders as repaired so far: freeing one folder of a loop is enough.
  return own.map((r) => {
    const path = new Set([r.id]);
    for (let id = r.folder; id !== undefined; id = folders.get(id)!.folder) {
      if (folders.has(id) && !path.has(id)) { path.add(id); continue; }
      // Only this row's own link is cut; a fault further up is cut at the row it belongs to.
      if (folders.has(r.folder!) && id !== r.id) return r;
      const row = free(r);
      if (row.kind === "folder") folders.set(row.id, row);
      return row;
    }
    return r;
  });
}

/** Every row's folder exists, and folders nest without a loop (a folder inside itself). */
function soundFolders(rows: Row[], folders: Set<string>): boolean {
  if (rows.some((r) => r.folder !== undefined && !folders.has(r.folder))) return false;
  const byId = new Map(rows.map((r) => [r.id, r]));
  return rows.every((r) => {
    const seen = new Set([r.id]);
    for (let id = r.folder; id; id = byId.get(id)?.folder) {
      if (seen.has(id)) return false;
      seen.add(id);
    }
    return true;
  });
}

function validRow(v: unknown): v is Row {
  if (!record(v) || !text(v.id) || !v.id || !optional(v.folder, text) || !optional(v.showWhen, text)) return false;
  switch (v.kind) {
    case "note": return text(v.text);
    case "image": return text(v.src) && imageSource(v.src) && text(v.name) && IMAGE_FIELDS.every(k => text(v[k]))
      && boolean(v.hidden) && optional(v.foreground, boolean);
    case "folder": return text(v.title) && boolean(v.collapsed) && boolean(v.hidden);
    case "table": return optional(v.hidden, boolean) && Array.isArray(v.columns) && v.columns.every(c => record(c) && text(c.id) && !!c.id && text(c.latex) && color(c.color) && boolean(c.hidden) && Array.isArray(c.values) && c.values.every(text)
      && optional(c.pointStyle, p => (POINT_SHAPES as readonly unknown[]).includes(p)) && optional(c.pointSize, n => finite(n) && n > 0 && n <= MAX_SIZE))
      && new Set(v.columns.map(c => c.id)).size === v.columns.length && optional(v.drag, boolean);
    case "expression": {
      if (!text(v.latex) || !color(v.color) || !boolean(v.hidden) || !(typeof v.lineStyle === "string" && ["solid", "dashed", "dotted"].includes(v.lineStyle))
        || !finite(v.lineWidth) || v.lineWidth <= 0 || v.lineWidth > MAX_SIZE || !finite(v.opacity) || v.opacity < 0 || v.opacity > 1
        || !optional(v.playing, boolean) || !optional(v.noSlider, boolean) || !optional(v.label, text) || !optional(v.click, text)
        || !optional(v.contours, n => integer(n, 0, MAX_CONTOURS)) || !optional(v.verticalContours, n => integer(n, 0, MAX_CONTOURS))) return false;
      const oneOf = (list: readonly string[]) => (x: unknown) => typeof x === "string" && list.includes(x);
      const positive = (x: unknown) => finite(x) && x > 0;
      const size = (x: unknown) => finite(x) && x > 0 && x <= MAX_SIZE;
      if (!optional(v.playSpeed, positive) || !optional(v.playMode, oneOf(PLAY_MODES))
        || !optional(v.pointStyle, oneOf(POINT_SHAPES)) || !optional(v.pointSize, size) || !optional(v.pointOutline, boolean) || !optional(v.pointOpacity, unit)
        || !optional(v.hidePoints, boolean) || !optional(v.connectPoints, boolean) || !optional(v.extend3d, boolean)
        || !optional(v.labelSize, size) || !optional(v.labelAngle, finite) || !optional(v.labelAnchor, oneOf([...LABEL_ANCHORS, "auto"]))
        || !optional(v.labelNoOutline, boolean) || !optional(v.labelOnHover, boolean)
        || !optional(v.fillOpacity, x => finite(x) && x >= 0 && x <= 1)) return false;
      if (!optional(v.slider, b => record(b) && finite(b.min) && finite(b.max) && b.min < b.max && Number.isFinite(b.max - b.min) && finite(b.step) && b.step >= 0)) return false;
      const domain = (d: unknown) => record(d) && text(d.min) && text(d.max);
      if (!optional(v.domain, domain) || !optional(v.surfaceDomain, d => record(d) && domain(d.u) && domain(d.v))
        || !optional(v.colorField, text) || !optional(v.hideLines, boolean)) return false;
      if (!optional(v.matrix, m => record(m) && integer(m.rows, 1, MAX_MATRIX_SIZE) && integer(m.cols, 1, MAX_MATRIX_SIZE)
        && Array.isArray(m.cells) && m.cells.length === m.rows && m.cells.every(r => Array.isArray(r) && r.length === m.cols && r.every(text)))) return false;
      if (!optional(v.matrixAfter, text)) return false;
      return optional(v.regression, r => record(r) && ["template", "x", "y", "residualVariable", "residualsRow"].every(k => optional(r[k], text))
        && optional(r.index, i => integer(i, 1, Number.MAX_SAFE_INTEGER)) && optional(r.logMode, boolean));
    }
    default: return false;
  }
}

/** Validate the schema used by the current app before its first render. */
export function validSavedGraph(value: unknown): value is SavedGraph {
  if (!record(value) || !text(value.title) || !Array.isArray(value.rows) || !value.rows.length || !value.rows.every(validRow)) return false;
  const ids = new Set(value.rows.map(r => r.id));
  const folders = new Set(value.rows.filter(r => r.kind === "folder").map(r => r.id));
  if (ids.size !== value.rows.length || !soundFolders(value.rows, folders)) return false;
  if (!validView(value.view)) return false;
  if (!optional(value.mode, m => m === "2d" || m === "3d")) return false;
  if (!optional(value.camera, c => record(c) && finite(c.azimuth) && finite(c.elevation) && finite(c.zoom) && c.zoom > 0 && optional(c.spin, finite))) return false;
  const s = value.settings;
  return s === undefined || (record(s)
    && BOOL_KEYS.every(k => optional(s[k], boolean)) && optional(s.perspective, unit)
    && ["xLabel", "yLabel", "xTickStep", "yTickStep"].every(k => optional(s[k], text))
    && ["xAxisArrowMode", "yAxisArrowMode"].every(k => optional(s[k], isAxisArrowMode))
    && optional(s.angleMode, m => m === "radians" || m === "degrees")
    && optional(s.decimals, n => integer(n, 0, 12)) && optional(s.sciAbove, n => integer(n, 2, 15))
    && optional(s.gridSpacing, n => integer(n, 30, 300))
    && optional(s.ticker, x => x === null || text(x)) && optional(s.tickerInterval, x => finite(x) && x >= 0));
}
