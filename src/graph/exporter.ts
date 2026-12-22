import { axisArrows, polarGuides, pointLabelLayout, quadrantClip, type ExportPointLabel } from "./guides";
import { PROJECTOR_SCALE } from "../state/model";
import type { Built2D } from "./layers";
import { Renderer2D, periodicPattern } from "./renderers/2d";
import type { ImplicitLayer, PointLayer, Transform } from "./types";
import { axisTicks, logAxes } from "./axes";
import { axisCaptions, NAME_SIZE, NUMBER_SIZE } from "./captions";
import { labelWidth } from "./grid";
import { useGraph } from "../state/store";
import type { ImagePlacement } from "./images";
import { setExportRatio } from "./scale";
import { saveFile } from "../io/save";

/** `paint` draws a frame synchronously: WebGL canvases are not preserved, so export reads them in the same task. */
type Plot = { canvases: () => HTMLCanvasElement[]; built: () => Built2D | null; transform: () => Transform; paint: () => boolean | void; images?: () => ImagePlacement[]; labels?: () => ExportPointLabel[];
  /** 3D: draw with full multisampling even while the view is being driven. */ rest?: (on: boolean) => void };
let active: Plot | null = null;

export function registerPlot(plot: Plot) {
  active = plot;
  return () => { if (active === plot) active = null; };
}

function download(blob: Blob, name: string) {
  return saveFile(blob, name);
}
/** Save a finished export under the graph's title. */
export const exportBlob = (blob: Blob, ext: string) => download(blob, fileName(ext));
const fileName = (ext: string) => `${useGraph.getState().title.trim().replace(/[^\p{L}\p{M}\p{N}_\- ]+/gu, "").replace(/\s+/g, "-").slice(0, 80) || "graph"}.${ext}`;

/** Decode the pictures of image rows for drawing into a canvas. A web image whose server
 *  does not allow cross-origin reads would make the export unreadable, so it is left out. */
async function pictures(images: ImagePlacement[]) {
  const loaded = await Promise.all(images.map(async (im) => {
    const img = new Image();
    if (!im.row.src.startsWith("data:")) img.crossOrigin = "anonymous";
    img.src = im.row.src;
    try { await img.decode(); return { im, img }; } catch { return null; }
  }));
  return loaded.filter((x) => x !== null);
}

/** A larger PNG: `scale` device pixels per CSS pixel, or a target `width` in pixels. */
export type ImageSize = { scale?: number; width?: number };

/** Limits keep one export inside GPU texture and memory budgets (4 sides x 4 bytes each, plus multisampling in 3D). */
export const MAX_EXPORT_SIDE = 8192, MAX_EXPORT_PIXELS = 16e6;

/** Device pixels per CSS pixel for a requested size, clamped to the limits. `clamped` says it was reduced. */
export function sizeRatio(css: { width: number; height: number }, size: ImageSize): { ratio: number; clamped: boolean } | null {
  if (!(css.width > 0) || !(css.height > 0)) return null;
  const want = size.scale ?? (size.width ? size.width / css.width : 0);
  if (!(want > 0) || !Number.isFinite(want)) return null;
  const cap = Math.min(MAX_EXPORT_SIDE / Math.max(css.width, css.height), Math.sqrt(MAX_EXPORT_PIXELS / (css.width * css.height)));
  const ratio = Math.min(want, cap);
  return { ratio, clamped: ratio < want };
}

/** A frame drawn while shaders compile or per-pixel curves refine is provisional:
 *  repaint across a few frames until it is final (bounded), then read it back. */
async function settleMore(plot: Plot, tries = 100): Promise<boolean> {
  const settle = () => new Promise<void>(resolve => { const t = setTimeout(resolve, 50); requestAnimationFrame(() => { clearTimeout(t); resolve(); }); });
  let complete = false;
  for (let i = 0; i < tries && !complete; i++) {
    await settle();
    if (active !== plot) return false;
    complete = plot.paint() !== false;
  }
  return active === plot;
}

type Snapshot = { canvas: HTMLCanvasElement; missing: number };

/** Paint the plot (at `ratio` device pixels per CSS pixel, when given) and composite what it shows
 *  into one canvas. The on-screen plot is repainted at its normal size afterwards. */
async function snapshot(plot: Plot, ratio: number | null = null): Promise<Snapshot | null> {
  const canvases = plot.canvases();
  if (!canvases.length) return null;
  if (ratio) { setExportRatio(ratio); plot.rest?.(true); }
  let frozen: HTMLCanvasElement[], transform: Transform, placed: ImagePlacement[], labels: ExportPointLabel[];
  try {
    // The first paint is synchronous: a plot that is already final is read in the same task.
    if (plot.paint() === false && !await settleMore(plot)) return null;
    if (active !== plot) return null;
    // Each paint draws the live view, which may have moved while waiting: read the
    // transform, images and labels synchronously with the pixels so they match.
    transform = { ...plot.transform() };
    placed = (plot.images?.() ?? []).map(im => ({ ...im, row: { ...im.row } }));
    labels = (plot.labels?.() ?? []).map(label => ({ ...label, row: { ...label.row } }));
    frozen = canvases.map(source => {
      const copy = document.createElement("canvas");
      copy.width = source.width; copy.height = source.height;
      copy.getContext("2d")!.drawImage(source, 0, 0);
      return copy;
    });
  } finally {
    if (ratio) { setExportRatio(null); plot.rest?.(false); if (active === plot) plot.paint(); }
  }
  const images = await pictures(placed);
  return { canvas: compositePNG(frozen, images, transform, labels), missing: placed.length - images.length };
}

/** Capture a run of settled frames at one resolution (`size`), for an animation. `body` calls
 *  `capture` once per frame; the on-screen plot is repainted at its normal size afterwards. */
export async function captureSequence(size: ImageSize, body: (capture: () => Promise<HTMLCanvasElement | null>, info: { width: number; height: number; clamped: boolean }) => Promise<void>): Promise<void> {
  const plot = active;
  const css = plot?.transform();
  const fit = css && sizeRatio(css, size);
  if (!plot || !css || !fit) return;
  const width = Math.round(css.width * fit.ratio), height = Math.round(css.height * fit.ratio);
  setExportRatio(fit.ratio); plot.rest?.(true);
  try {
    await body(async () => {
      const frame = active === plot ? (await snapshot(plot))?.canvas ?? null : null;
      return frame && fitFrame(frame, width, height);
    }, { width, height, clamped: fit.clamped });
  } finally { setExportRatio(null); plot.rest?.(false); if (active === plot) plot.paint(); }
}

/** Every frame of an animation has the first one's size: if the pane was resized since, the
 *  picture is scaled to fit inside it, on the graph's paper. */
function fitFrame(frame: HTMLCanvasElement, width: number, height: number): HTMLCanvasElement {
  if (frame.width === width && frame.height === height) return frame;
  const out = document.createElement("canvas");
  out.width = width; out.height = height;
  const ctx = out.getContext("2d")!;
  ctx.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--graph").trim();
  ctx.fillRect(0, 0, width, height);
  const scale = Math.min(width / frame.width, height / frame.height), w = frame.width * scale, h = frame.height * scale;
  ctx.drawImage(frame, (width - w) / 2, (height - h) / 2, w, h);
  return out;
}

/** The canvases already hold the frame; stack them in order, with image rows between the grid
 *  and the graphs (or over the graphs, for foreground images). A `size` paints once at that
 *  resolution and restores the view. */
export async function exportPNG(size: ImageSize = {}): Promise<string | null> {
  const plot = active;
  if (!plot) return null;
  const fit = sizeRatio(plot.transform(), size);
  const shot = await snapshot(plot, fit?.ratio ?? null);
  if (!shot) return null;
  const blob = await new Promise<Blob | null>(resolve => shot.canvas.toBlob(resolve, "image/png"));
  if (blob) download(blob, fileName("png"));
  const notes = [];
  if (shot.missing) notes.push(`${shot.missing} image${shot.missing === 1 ? "" : "s"} could not be included in the PNG export.`);
  if (fit?.clamped) notes.push(`The size was reduced to ${shot.canvas.width} x ${shot.canvas.height} pixels, the most one export can hold.`);
  return notes.join(" ") || null;
}

/** WebGL canvases are not preserved: paint and read back in one task. */
function compositePNG(canvases: HTMLCanvasElement[], images: Awaited<ReturnType<typeof pictures>>, t: Transform, labels: ExportPointLabel[]): HTMLCanvasElement {
  const [grid, ...rest] = canvases;
  const out = document.createElement("canvas");
  out.width = grid.width;
  out.height = grid.height;
  const ctx = out.getContext("2d")!;
  const place = (foreground: boolean) => {
    for (const { im, img } of images) if (!!im.row.foreground === foreground) {
      const w = Math.abs(im.width) * t.sx, h = Math.abs(im.height) * t.sy;
      ctx.save();
      ctx.scale(out.width / t.width, out.height / t.height);
      ctx.translate(t.width / 2 + (im.x - t.cx) * t.sx, t.height / 2 - (im.y - t.cy) * t.sy);
      ctx.rotate(-im.angle);
      ctx.scale(Math.sign(im.width), Math.sign(im.height));
      ctx.globalAlpha = im.opacity;
      ctx.drawImage(img, -w / 2, -h / 2, w, h);
      ctx.restore();
    }
  };
  ctx.drawImage(grid, 0, 0);
  place(false);
  rest.forEach((c, i) => { ctx.drawImage(c, 0, 0); if (i === 0) place(true); });
  drawLabels(ctx, labels, t);
  return out;
}

/** Persistent point labels are HTML overlays on screen; the PNG export draws the same text,
 *  placement and halo from the same resolved labels. */
function drawLabels(ctx: CanvasRenderingContext2D, labels: ExportPointLabel[], t: Transform) {
  if (!labels.length || !t.width || !t.height) return;
  const css = getComputedStyle(document.documentElement);
  ctx.save();
  ctx.scale(ctx.canvas.width / t.width, ctx.canvas.height / t.height);
  ctx.fillStyle = css.getPropertyValue("--text").trim();
  ctx.shadowColor = css.getPropertyValue("--graph").trim();
  ctx.textBaseline = "middle";
  for (const label of labels) {
    const sx = t.width / 2 + (label.x - t.cx) * t.sx, sy = t.height / 2 - (label.y - t.cy) * t.sy;
    const { size, x, y, dx, dy, angle } = pointLabelLayout(label.row, { x: sx, y: sy, width: t.width, height: t.height, text: labelWidth(label.text, 15 * (label.row.labelSize ?? 1)) });
    ctx.save();
    ctx.font = `${size}px 'Latin Modern', serif`;
    ctx.translate(sx, sy);
    ctx.rotate(angle);
    ctx.shadowBlur = label.row.labelNoOutline ? 0 : 5 * (ctx.canvas.width / t.width);
    ctx.fillText(label.text, x * ctx.measureText(label.text).width + dx, (y + 0.5) * 1.2 * size + dy);
    ctx.restore();
  }
  ctx.restore();
}

/** Embed the bytes of remote pictures so the SVG works offline. */
async function embeddedImage(src: string): Promise<string | null> {
  if (src.startsWith("data:image/")) return src;
  return dataUrl(src, "image/");
}

/** The bytes at an address as a `data:` URL, or null if they cannot be read or are not of `type`. */
async function dataUrl(src: string, type = ""): Promise<string | null> {
  try {
    const response = await fetch(src);
    if (!response.ok) return null;
    const blob = await response.blob();
    if (!blob.type.startsWith(type)) return null;
    return await new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onerror = () => reject(reader.error);
      reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : null);
      reader.readAsDataURL(blob);
    });
  } catch {
    return null;
  }
}

/** An image row as an SVG `<image>`, placed as the plot draws it. */
function svgImage(im: ImagePlacement, t: Transform, src: string) {
  const w = Math.abs(im.width) * t.sx, h = Math.abs(im.height) * t.sy;
  const x = t.width / 2 + (im.x - t.cx) * t.sx, y = t.height / 2 - (im.y - t.cy) * t.sy;
  const transform = `translate(${x.toFixed(2)} ${y.toFixed(2)}) rotate(${(-im.angle * 180 / Math.PI).toFixed(4)}) scale(${Math.sign(im.width)} ${Math.sign(im.height)})`;
  return `<image href="${xml(src)}" x="${(-w / 2).toFixed(2)}" y="${(-h / 2).toFixed(2)}" width="${w.toFixed(2)}" height="${h.toFixed(2)}" preserveAspectRatio="none" opacity="${im.opacity}" transform="${transform}"/>`;
}

const hex = (c: readonly [number, number, number, number?]) => `#${[c[0], c[1], c[2]].map(v => Math.round(v * 255).toString(16).padStart(2, "0")).join("")}`;
const xml = (s: string) => s.replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&apos;" })[c]!);

/** The app's own faces that `texts` are set in, as a `<style>` for an SVG: opened as a file, it has
 *  no other way to the font. Read from the page's style sheets, so each keeps its metrics and range. */
async function embeddedFonts(texts: { text: string; italic: boolean }[]): Promise<string> {
  const faces: string[] = [];
  for (const sheet of document.styleSheets ?? []) {
    let rules: CSSRuleList;
    try { rules = sheet.cssRules; } catch { continue; } // a style sheet from another site
    for (const rule of rules) {
      if (!(rule instanceof CSSFontFaceRule)) continue;
      const css = rule.style, value = (name: string) => css.getPropertyValue(name);
      if (!/latin modern/i.test(value("font-family")) || !/^(400|normal|)$/.test(value("font-weight"))) continue;
      const range = value("unicode-range"), italic = value("font-style") === "italic";
      if (!texts.some((t) => t.italic === italic && [...t.text].some((c) => inRange(c.codePointAt(0)!, range)))) continue;
      const url = /url\(["']?([^"')]+)["']?\)/.exec(value("src"))?.[1];
      const data = url && await dataUrl(new URL(url, sheet.href ?? document.baseURI).href);
      if (!data) continue;
      const kept = ["font-style", "font-weight", "ascent-override", "descent-override", "line-gap-override", "unicode-range"]
        .map((name) => [name, value(name)]).filter(([, v]) => v).map(([name, v]) => `${name}:${v}`);
      faces.push(`@font-face{font-family:"Latin Modern";${kept.join(";")};src:url(${data.replace(/^data:[^;,]*/, "data:font/woff2")}) format("woff2")}`);
    }
  }
  return faces.length ? `<style>${faces.join("")}</style>` : "";
}
/** Whether a CSS `unicode-range` covers a character; the text cuts have none and take the rest. */
export function inRange(code: number, range: string): boolean {
  if (!range || /^U\+0-10FFFF$/i.test(range.trim())) return true;
  return range.split(",").some((part) => {
    const [lo, hi = lo] = part.trim().replace(/^U\+/i, "").split("-").map((v) => parseInt(v, 16));
    return code >= lo && code <= hi;
  });
}

/** The order the renderer's passes draw in: every shader layer lies under every line. */
export const SVG_ORDER = { fill: 0, implicit: 1, line: 2, periodic: 3, point: 4 } as const;

/** Vector export of the 2D view: grid, axes, numbers and every visible layer. */
export async function exportSVG(): Promise<string | null> {
  const plot = active;
  const b = plot?.built(), t = plot?.transform();
  if (!plot || !b || !t) return null;
  const name = fileName("svg");
  const css = getComputedStyle(document.documentElement), v = (n: string) => css.getPropertyValue(n).trim();
  const { width: W, height: H } = t;
  const X = (x: number) => (W / 2 + (x - t.cx) * t.sx).toFixed(2), Y = (y: number) => (H / 2 - (y - t.cy) * t.sy).toFixed(2);
  const s = useGraph.getState().settings;
  const out: string[] = [];
  out.push(`<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" font-family="Latin Modern, CMU Serif, serif">`);
  out.push(`<defs><clipPath id="v"><rect width="${W}" height="${H}"/></clipPath></defs><rect width="${W}" height="${H}" fill="${v("--graph")}"/>`);
  const fontsAt = out.length;
  out.push("", `<g clip-path="url(#v)">`);
  // Every string drawn, with its style, for the font to embed.
  const texts: { text: string; italic: boolean }[] = [];
  const x0 = t.cx - W / 2 / t.sx, x1 = t.cx + W / 2 / t.sx, y0 = t.cy - H / 2 / t.sy, y1 = t.cy + H / 2 / t.sy;
  const log = logAxes(s);
  const gx = axisTicks(log.x, x0, x1, t.sx, s.gridSpacing, s.xTickStep), gy = axisTicks(log.y, y0, y1, t.sy, s.gridSpacing, s.yTickStep);
  const lines = (xs: number[], ys: number[], color: string) => {
    let d = "";
    for (const x of xs) d += `M${X(x)} 0V${H}`;
    for (const y of ys) d += `M0 ${Y(y)}H${W}`;
    out.push(`<path d="${d}" stroke="${color}" stroke-width="${scale}" fill="none"/>`);
  };
  const scale = s.projector ? PROJECTOR_SCALE : 1;
  // A log axis has no zero: the other axis is pinned to the edge, as when the origin is off screen.
  const origin = { x: log.x ? -1 : Number(X(0)), y: log.y ? H + 1 : Number(Y(0)) };
  const quadrant = s.firstQuadrant && !log.x && !log.y;
  if (quadrant) {
    const clip = quadrantClip(t, origin);
    out.push(`<defs><clipPath id="quadrant"><rect x="${clip.x}" width="${clip.width}" height="${clip.height}"/></clipPath></defs><g clip-path="url(#quadrant)">`);
  }
  if (s.grid && s.polarGrid && gx.step && gy.step) {
    for (const group of polarGuides(t, origin, Math.min(gx.step.major, gy.step.major), Math.min(gx.step.minor, gy.step.minor), s.minorGrid)) {
      out.push(`<g stroke="${v(group.minor ? "--grid-2" : "--grid")}" stroke-width="${scale}" fill="none">`);
      for (const r of group.radii) out.push(`<ellipse cx="${origin.x}" cy="${origin.y}" rx="${r * t.sx}" ry="${r * t.sy}"/>`);
      for (const [x, y, endX, endY] of group.rays) out.push(`<path d="M${x} ${y}L${endX} ${endY}"/>`);
      out.push("</g>");
    }
  } else if (s.grid) {
    if (s.minorGrid) lines(gx.minor, gy.minor, v("--grid-2"));
    lines(gx.major, gy.major, v("--grid"));
  }
  const showX = s.xAxis && origin.y >= 0 && origin.y <= H;
  const showY = s.yAxis && origin.x >= 0 && origin.x <= W;
  if (showX) out.push(`<path d="M0 ${Y(0)}H${W}" stroke="${v("--axis")}" stroke-width="${1.8 * scale}"/>`);
  if (showY) out.push(`<path d="M${X(0)} 0V${H}" stroke="${v("--axis")}" stroke-width="${1.8 * scale}"/>`);
  if (quadrant) out.push("</g>");
  const ax = Math.min(H, Math.max(0, origin.y)), ay = Math.min(W, Math.max(0, origin.x));
  for (const [x, y, dx, dy] of axisArrows(s, W, H, ax, ay, showX, showY)) {
    out.push(`<path d="M${x} ${y}L${x - dx * 9 - dy * 4} ${y - dy * 9 + dx * 4}L${x - dx * 9 + dy * 4} ${y - dy * 9 - dx * 4}Z" fill="${v("--axis")}"/>`);
  }
  const captions = axisCaptions({ settings: s, width: W, height: H, scale, log, x: gx, y: gy, origin, toX: (x) => Number(X(x)), toY: (y) => Number(Y(y)),
    measure: (text, name) => labelWidth(text, (name ? NAME_SIZE : NUMBER_SIZE) * scale, name) });
  for (const [list, name] of [[captions.numbers, false], [captions.names, true]] as const) for (const c of list) {
    const size = (name ? NAME_SIZE : NUMBER_SIZE) * scale;
    texts.push({ text: c.text, italic: name });
    // SVG places text by its baseline; these are where a canvas puts it in this font (0.8 em ascent, fonts.css).
    const y = c.y + size * (c.baseline === "top" ? 0.8 : c.baseline === "middle" ? 0.31 : -0.25);
    out.push(`<text x="${c.x.toFixed(1)}" y="${y.toFixed(1)}" font-size="${size}"${name ? ' font-style="italic"' : ""} fill="${v(name ? "--text" : "--muted")}" text-anchor="${c.align === "left" ? "start" : c.align === "right" ? "end" : "middle"}" stroke="${v("--graph")}" stroke-width="4" paint-order="stroke">${xml(c.text)}</text>`);
  }
  const images = plot.images?.() ?? [];
  const embed = (foreground: boolean) => {
    const index = out.length;
    out.push("");
    return Promise.all(images.filter(im => !!im.row.foreground === foreground).map(async im => {
      const src = await embeddedImage(im.row.src);
      return src && svgImage(im, t, src);
    })).then(markup => {
      out[index] = markup.filter(s => s !== null).join("\n");
      return markup.filter(s => s === null).length;
    });
  };
  const backgroundImages = embed(false);
  for (const layer of [...b.layers].sort((a, c) => SVG_ORDER[a.kind] - SVG_ORDER[c.kind])) {
    const color = hex(layer.color);
    if (layer.kind === "fill") {
      if (layer.fallbackFor) continue;
      let d = "";
      const tr = layer.triangles;
      for (let i = 0; i < tr.length; i += 6) d += `M${X(tr[i])} ${Y(tr[i + 1])}L${X(tr[i + 2])} ${Y(tr[i + 3])}L${X(tr[i + 4])} ${Y(tr[i + 5])}Z`;
      out.push(`<path d="${d}" fill="${color}" fill-opacity="${layer.alpha.toFixed(3)}"/>`);
    } else if (layer.kind === "line") {
      if(layer.fallbackFor) continue;
      const dash = layer.dash === "dashed" ? ` stroke-dasharray="${layer.width * 3} ${layer.width * 2.2}"` : layer.dash === "dotted" ? ` stroke-dasharray="0.01 ${layer.width * 2.2}"` : "";
      if (layer.colored) {
        // One stroke per segment, in the mean of its end colors: SVG has no per-vertex stroke color.
        const strokes: string[] = [];
        for (const path of layer.paths) for (let i = 1, arc = 0; i < path.length; i++) {
          const a = path[i - 1], c = path[i];
          if (!Number.isFinite(a.x + a.y + c.x + c.y)) { arc = 0; continue; }
          // Each segment is its own path: start its dashes where the curve has got to.
          const offset = dash ? ` stroke-dashoffset="${arc.toFixed(2)}"` : "";
          arc += Math.hypot((c.x - a.x) * t.sx, (c.y - a.y) * t.sy);
          const ca = a.c ?? layer.color, cb = c.c ?? layer.color;
          const alpha = layer.alpha * ((ca[3] ?? 1) + (cb[3] ?? 1)) / 2;
          strokes.push(`<path d="M${X(a.x)} ${Y(a.y)}L${X(c.x)} ${Y(c.y)}" stroke="${hex([(ca[0] + cb[0]) / 2, (ca[1] + cb[1]) / 2, (ca[2] + cb[2]) / 2])}" stroke-opacity="${alpha}"${offset}/>`);
        }
        out.push(`<g fill="none" stroke-width="${layer.width}" stroke-linecap="round" stroke-linejoin="round"${dash}>${strokes.join("")}</g>`);
        continue;
      }
      let d = "";
      for (const path of layer.paths) {
        let pen = false;
        for (const p of path) {
          if (!Number.isFinite(p.x + p.y)) { pen = false; continue; }
          d += `${pen ? "L" : "M"}${X(p.x)} ${Y(p.y)}`;
          pen = true;
        }
      }
      out.push(`<path d="${d}" fill="none" stroke="${color}" stroke-opacity="${layer.alpha}" stroke-width="${layer.width}" stroke-linecap="round" stroke-linejoin="round"${dash}/>`);
    } else if (layer.kind === "implicit") {
      const url=await implicitImage(layer,t);
      out.push(`<image x="0" y="0" width="${W}" height="${H}" href="${url}"/>`);
    } else if (layer.kind === "periodic") {
      const { period, phase } = periodicPattern(layer, { ...t, dpr: 1 });
      const dash = layer.dash === "dashed" ? ` stroke-dasharray="${layer.width * 3} ${layer.width * 2.2}"` : layer.dash === "dotted" ? ` stroke-dasharray="0.01 ${layer.width * 2.2}"` : "";
      if (period < 2 && layer.dash === "solid") {
        out.push(`<rect width="${W}" height="${H}" fill="${color}" fill-opacity="${layer.alpha * Math.min(1, layer.width / period)}"/>`);
      } else {
        const id = `periodic-${out.length}`, vertical = layer.axis === "x";
        const pw = vertical ? period : W, ph = vertical ? H : period;
        const x = vertical ? W / 2 - phase : 0, y = vertical ? 0 : H / 2 + phase;
        const d = vertical ? `M0 0V${H}M${period} 0V${H}` : `M0 0H${W}M0 ${period}H${W}`;
        out.push(`<defs><pattern id="${id}" patternUnits="userSpaceOnUse" x="${x}" y="${y}" width="${pw}" height="${ph}"><path d="${d}" fill="none" stroke="${color}" stroke-opacity="${layer.alpha}" stroke-width="${layer.width}" stroke-linecap="round"${dash}/></pattern></defs><rect width="${W}" height="${H}" fill="url(#${id})"/>`);
      }
    } else {
      for (const p of layer.points) {
        const own = p.c ? hex(p.c) : color;
        out.push(svgMark(layer.shape ?? (layer.open ? "open" : "point"), Number(X(p.x)), Number(Y(p.y)), layer.size, own, layer.alpha * (p.c?.[3] ?? 1), layer.outline ? v("--graph") : undefined, v("--graph")));
      }
    }
  }
  const foregroundImages = embed(true);
  const labels = plot.labels?.() ?? [];
  for (const label of labels) {
    texts.push({ text: label.text, italic: false });
    const px = Number(X(label.x)), py = Number(Y(label.y));
    const { size, x, y, dx, dy, angle } = pointLabelLayout(label.row, { x: px, y: py, width: W, height: H, text: labelWidth(label.text, 15 * (label.row.labelSize ?? 1)) });
    const anchor = x === -1 ? "end" : x === -0.5 ? "middle" : "start";
    const halo = label.row.labelNoOutline ? "" : ` stroke="${v("--graph")}" stroke-width="4" paint-order="stroke" stroke-linejoin="round"`;
    out.push(`<text x="${px + dx}" y="${py + (y + 0.5) * 1.2 * size + dy}" font-size="${size}" fill="${v("--text")}" text-anchor="${anchor}" dominant-baseline="central" transform="rotate(${(angle * 180 / Math.PI).toFixed(4)} ${px} ${py})"${halo}>${xml(label.text)}</text>`);
  }
  out.push(`</g></svg>`);
  const missing = (await backgroundImages) + (await foregroundImages);
  out[fontsAt] = await embeddedFonts(texts);
  download(new Blob([out.join("\n")], { type: "image/svg+xml" }), name);
  return missing ? `${missing} image${missing === 1 ? "" : "s"} could not be included in the SVG export.` : null;
}

/** One point mark in SVG, in the proportions the point shader draws (see POINT_FS). */
function svgMark(shape: NonNullable<PointLayer["shape"]>, x: number, y: number, s: number, color: string, alpha: number, outline: string | undefined, background: string): string {
  const halo = outline ? ` stroke="${outline}" stroke-width="4" paint-order="stroke"` : "";
  const fill = `fill="${color}" fill-opacity="${alpha}"${halo}`;
  const w = 2 * Math.max(1, 0.24 * s);
  const bar = (d: string) => (outline ? `<path d="${d}" stroke="${outline}" stroke-width="${w + 4}" stroke-linecap="butt"/>` : "")
    + `<path d="${d}" stroke="${color}" stroke-opacity="${alpha}" stroke-width="${w}" stroke-linecap="butt"/>`;
  const polygon = (points: [number, number][]) => `<polygon points="${points.map(([px, py]) => `${x + px},${y + py}`).join(" ")}" ${fill}/>`;
  switch (shape) {
    case "open": return `<circle cx="${x}" cy="${y}" r="${Math.max(1, s - 1)}" fill="${background}" stroke="${color}" stroke-width="2" stroke-opacity="${alpha}"/>`;
    case "cross": { const c = s / Math.SQRT2; return bar(`M${x - c} ${y - c}L${x + c} ${y + c}M${x + c} ${y - c}L${x - c} ${y + c}`); }
    case "plus": return bar(`M${x - s} ${y}H${x + s}M${x} ${y - s}V${y + s}`);
    case "square": { const h = 0.86 * s; return `<rect x="${x - h}" y="${y - h}" width="${2 * h}" height="${2 * h}" ${fill}/>`; }
    case "diamond": { const h = 1.25 * s; return polygon([[0, -h], [h, 0], [0, h], [-h, 0]]); }
    case "triangle": { const r = 1.15 * s, k = Math.sqrt(3), dy = 0.25 * r; return polygon([[-r, r / k + dy], [r, r / k + dy], [0, -2 * r / k + dy]]); }
    case "star": {
      const outer = 1.35 * s, inner = 0.45 * outer;
      return polygon(Array.from({ length: 10 }, (_, i) => {
        const r = i % 2 ? inner : outer, a = -Math.PI / 2 + (i * Math.PI) / 5;
        return [r * Math.cos(a), r * Math.sin(a)] as [number, number];
      }));
    }
    default: return `<circle cx="${x}" cy="${y}" r="${s}" ${fill}/>`;
  }
}

/** Preserve GPU curves in SVG as transparent raster layers. Other geometry stays
 * vector. Drawing and readback share a task, as required by unpreserved WebGL. */
async function implicitImage(layer: ImplicitLayer & { id: string }, transform: Transform): Promise<string> {
  const canvas=document.createElement("canvas");
  let pending=false, failure:Error|null=null;
  const renderer=new Renderer2D(canvas,error=>{failure=error;},()=>{pending=true;});
  try {
    renderer.setLayers([layer],{x:transform.cx,y:transform.cy},transform.sx);
    for(let i=0;i<120;i++) {
      pending=false;renderer.draw(transform);
      if(failure) throw failure;
      if(!pending) return canvas.toDataURL("image/png");
      await new Promise<void>(resolve=>requestAnimationFrame(()=>resolve()));
    }
    throw new Error("Expression shader export compilation timed out");
  } finally {renderer.dispose();}
}
