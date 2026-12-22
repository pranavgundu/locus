import type { GraphSettings } from "../state/model";
import type { AxisTicks, LogAxes } from "./axes";

export type Rect = { x: number; y: number; w: number; h: number };
/** One string on the axes, placed in screen coordinates. */
export type Caption = { text: string; x: number; y: number; align: "left" | "center" | "right"; baseline: "top" | "middle" | "bottom" };

export const NUMBER_SIZE = 13, NAME_SIZE = 16;
const overlaps = (a: Rect, b: Rect, gap = 0) => a.x < b.x + b.w + gap && b.x < a.x + a.w + gap && a.y < b.y + b.h + gap && b.y < a.y + a.h + gap;

/** Label every 1st, 2nd, 5th, 10th… tick (every 1st, 2nd, 4th… multiple of π), the fewest skipped that keeps `room` px between labels. */
export function labelStride(gap: number, room: number, pi = false): number {
  if (!(gap > 0) || gap >= room) return 1;
  for (let k = 1; k < 1e15; k *= pi ? 2 : 10) for (const m of pi ? [2] : [2, 5, 10]) if (gap * k * m >= room) return k * m;
  return 1e15;
}

/** A name cut short with an ellipsis where it would run off the graph. */
export function fitName(text: string, room: number, measure: (text: string, name: boolean) => number): string {
  if (!text || measure(text, true) <= room) return text;
  let lo = 0, hi = text.length;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (measure(`${text.slice(0, mid).trimEnd()}…`, true) <= room) lo = mid; else hi = mid - 1;
  }
  return lo ? `${text.slice(0, lo).trimEnd()}…` : "";
}

/**
 * The numbers and names of the 2D axes: which are shown and where. Names come first and numbers give way to
 * them, to each other and to `avoid` (the zoom buttons, which only the screen has). `key` changes whenever the
 * layout does something other than move with the view.
 */
export function axisCaptions(a: {
  settings: GraphSettings; width: number; height: number; scale: number; log: LogAxes;
  x: AxisTicks; y: AxisTicks; toX: (v: number) => number; toY: (v: number) => number;
  /** Where the axes cross, off screen when a log axis has no zero. */
  origin: { x: number; y: number };
  measure: (text: string, name: boolean) => number;
  avoid?: Rect | null;
}): { numbers: Caption[]; names: Caption[]; key: string } {
  const { settings: s, width, height, scale, log, origin, measure, avoid } = a;
  // Axes off screen keep their numbers at the edge.
  const ax = Math.round(Math.min(Math.max(origin.y, 0), height)) + 0.5, ay = Math.round(Math.min(Math.max(origin.x, 0), width)) + 0.5;
  const placed: Rect[] = [], names: Caption[] = [], numbers: Caption[] = [];
  const box = (c: Caption, w: number, h: number): Rect => ({
    x: c.align === "left" ? c.x : c.align === "right" ? c.x - w : c.x - w / 2,
    y: c.baseline === "top" ? c.y : c.baseline === "bottom" ? c.y - h : c.y - h / 2, w, h });
  const covered = (r: Rect) => !!avoid && overlaps(r, avoid, 4);

  const nameHeight = NAME_SIZE * 1.2 * scale;
  // The y-axis name stands right of the axis, clear of the zoom buttons, or left where that is roomier.
  const xName = fitName(s.xLabel, width - 24, measure), yName = fitName(s.yLabel, Math.max((avoid ? avoid.x - 8 : width) - ay - 20, ay - 20), measure);
  if (s.xAxis && xName) {
    const w = measure(xName, true), above = ax - 6 - nameHeight >= 0;
    const c: Caption = { text: xName, x: width - 12, y: above ? ax - 6 : ax + 6, align: "right", baseline: above ? "bottom" : "top" };
    if (covered(box(c, w, nameHeight))) c.x = avoid!.x - 8;
    names.push(c); placed.push(box(c, w, nameHeight));
  }
  if (s.yAxis && yName) {
    const w = measure(yName, true);
    let c: Caption = { text: yName, x: ay + 8, y: 10, align: "left", baseline: "top" };
    if (c.x + w > width - 4 || covered(box(c, w, nameHeight))) c = { ...c, x: ay - 8, align: "right" };
    if (covered(box(c, w, nameHeight))) c.x = Math.min(c.x, avoid!.x - 8);
    // Both names in one corner: this one goes under the other, its axis and the numbers.
    for (const r of [...placed]) if (overlaps(r, box(c, w, nameHeight))) c.y = r.y + r.h + 12 + NUMBER_SIZE * scale;
    names.push(c); placed.push(box(c, w, nameHeight));
  }

  const h = NUMBER_SIZE * scale;
  const put = (c: Caption, w: number, gap: number) => {
    const r = box(c, w, h);
    if (covered(r) || placed.some((p) => overlaps(p, r, gap))) return;
    placed.push(r); numbers.push(c);
  };
  /** The labels an axis may show, thinned so that neighbours keep clear; `room` is what the widest needs. */
  const chosen = (ticks: AxisTicks, at: (v: number) => number, isLog: boolean, size: (w: number) => number) => {
    let all = ticks.major.flatMap((v) => {
      const text = ticks.label(v);
      return text === null || (s.firstQuadrant && !isLog && v < 0) ? [] : [{ v, text, at: at(v), w: measure(text, false) }];
    });
    const widest = all.reduce((m, l) => Math.max(m, l.w), 0);
    let stride = 1;
    if (ticks.index && ticks.major.length > 1) {
      const gap = ticks.major.slice(1).reduce((m, v, i) => Math.min(m, Math.abs(at(v) - at(ticks.major[i]))), Infinity);
      stride = labelStride(gap, size(widest), ticks.step?.pi);
      if (stride > 1) all = all.filter((l) => ticks.index!(l.v) % stride === 0);
    } else if (isLog) {
      // Uneven log ticks: the powers of ten are placed first and the rest fill in between.
      const power = (v: number) => (Math.abs(v - Math.round(v)) < 1e-9 ? 0 : 1);
      all.sort((p, q) => power(p.v) - power(q.v) || p.v - q.v);
    }
    return { all, widest, stride };
  };
  let key = "";
  if (s.axisNumbers && s.xAxis && s.xAxisNumbers) {
    const below = ax + 16 * scale > height - 4;
    const { all, stride } = chosen(a.x, a.toX, log.x, (w) => w + 8 * scale);
    key += `x${stride}${below}`;
    for (const l of all) {
      const edge = Math.max(12, l.w / 2 + 2);
      if (l.at < edge || l.at > width - edge) continue;
      put({ text: l.text, x: l.at, y: below ? ax - 4 : ax + 4, align: "center", baseline: below ? "bottom" : "top" }, l.w, 4 * scale);
    }
    if (s.yAxisNumbers && s.yAxis && origin.x >= 0 && origin.x <= width && origin.y >= 0 && origin.y <= height) {
      put({ text: "0", x: ay - 5, y: below ? ax - 4 : ax + 4, align: "right", baseline: below ? "bottom" : "top" }, measure("0", false), 0);
    }
  }
  if (s.axisNumbers && s.yAxis && s.yAxisNumbers) {
    const { all, widest, stride } = chosen(a.y, a.toY, log.y, () => h + 3 * scale);
    // Numbers stand left of the axis unless the widest would be cut off there.
    const flip = ay - 6 - widest < 2;
    key += `y${stride}${flip}`;
    for (const l of all) {
      if (l.at < 10 || l.at > height - 10) continue;
      put({ text: l.text, x: flip ? ay + 6 : ay - 6, y: l.at, align: flip ? "left" : "right", baseline: "middle" }, l.w, 1);
    }
  }
  return { numbers, names, key: `${key}${avoid ? `|${avoid.x},${avoid.y},${avoid.w},${avoid.h}` : ""}` };
}
