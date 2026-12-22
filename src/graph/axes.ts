/**
 * Logarithmic axes.
 *
 * Along a log axis the graph works in view coordinates: the stored view, the renderer, panning
 * and zooming all use u = log₁₀ x, so they stay linear, and the engine returns geometry in the
 * same coordinates (see `crates/core/src/graphing/sampling/axes.rs`). Only what a person
 * reads or types (tick labels, coordinates, typed bounds, dragged points) converts to and
 * from the real value 10ᵘ.
 */
import type { GraphSettings, View2D } from "../state/model";
import { DEFAULT_VIEW, squareUnits } from "../state/model";
import { gridStep, gridValues, parseTickStep, tickLabel } from "./ticks";

export type LogAxes = { x: boolean; y: boolean };
type Pt = { x: number; y: number };

export const logAxes = (s: Pick<GraphSettings, "xLog" | "yLog">): LogAxes => ({ x: !!s.xLog, y: !!s.yLog });
export const anyLog = (s: Pick<GraphSettings, "xLog" | "yLog">) => !!(s.xLog || s.yLog);

/** The value a view coordinate stands for. */
export const realValue = (log: boolean, v: number) => (log ? 10 ** v : v);
/** The view coordinate of a value; NaN for a value a log axis cannot show. */
export const viewValue = (log: boolean, v: number) => (!log ? v : v > 0 ? Math.log10(v) : NaN);
export const realPoint = (p: Pt, a: LogAxes): Pt => ({ x: realValue(a.x, p.x), y: realValue(a.y, p.y) });

export { squareUnits };

/** A log axis opens on 0.1 to 1000. */
const LOG_RANGE: [number, number] = [-1, 3];

export function defaultView(a: LogAxes): View2D {
  return {
    xMin: a.x ? LOG_RANGE[0] : DEFAULT_VIEW.xMin, xMax: a.x ? LOG_RANGE[1] : DEFAULT_VIEW.xMax,
    yMin: a.y ? LOG_RANGE[0] : DEFAULT_VIEW.yMin, yMax: a.y ? LOG_RANGE[1] : DEFAULT_VIEW.yMax,
  };
}

/** One axis's range when it switches between linear and log, keeping what is in view where it can. */
function convertRange(lo: number, hi: number, toLog: boolean): [number, number] {
  if (!toLog) return [10 ** lo, 10 ** hi];
  // The positive part of the range, at least a decade of it; nothing positive gives the default.
  if (!(hi > 0)) return LOG_RANGE;
  const top = Math.log10(hi), bottom = lo > 0 ? Math.log10(lo) : top - 4;
  return top - bottom < 1 ? [top - 1, top] : [bottom, top];
}

export function convertView(view: View2D, from: LogAxes, to: LogAxes): View2D {
  const [xMin, xMax] = from.x === to.x ? [view.xMin, view.xMax] : convertRange(view.xMin, view.xMax, to.x);
  const [yMin, yMax] = from.y === to.y ? [view.yMin, view.yMax] : convertRange(view.yMin, view.yMax, to.y);
  return { xMin, xMax, yMin, yMax };
}

export type AxisTicks = {
  major: number[];
  minor: number[];
  /** The label for a major tick, or null for none (0 on a linear axis is labelled once, at the origin). */
  label: (v: number) => string | null;
  /** The linear grid step, for the polar grid; absent on a log axis. */
  step?: { major: number; minor: number; pi?: boolean };
  /** Which tick a value is, counted from zero; absent where ticks are unevenly spaced. */
  index?: (v: number) => number;
};

/** Gridlines and labels for one axis showing view coordinates `lo` to `hi` at `pixels` per unit. */
export function axisTicks(log: boolean, lo: number, hi: number, pixels: number, spacing: number, typedStep?: string): AxisTicks {
  if (log) return logTicks(lo, hi, pixels, spacing);
  const st = gridStep(1 / pixels, spacing, parseTickStep(typedStep));
  return {
    major: gridValues(lo, hi, st.major), minor: gridValues(lo, hi, st.minor), step: st, index: (v) => Math.round(v / st.major),
    label: (v) => (Math.abs(v) < st.major * 1e-9 ? null : tickLabel(v, st.major, st.pi)),
  };
}

const DECADE_STEPS = [1, 2, 3, 5, 10, 20, 25, 50, 100];
/** Mantissas labelled within a decade, coarsest first, with the minors between them. */
const MANTISSAS: { major: number[]; minor: number[]; gap: number }[] = [
  { major: [1], minor: [2, 3, 4, 5, 6, 7, 8, 9], gap: 1 },
  { major: [1, 2, 5], minor: [3, 4, 6, 7, 8, 9], gap: Math.log10(2) },
  { major: [1, 2, 3, 4, 5, 6, 7, 8, 9], minor: [1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5], gap: Math.log10(10 / 9) },
];

/**
 * Ticks for a log axis from decade `lo` to decade `hi`, `perDecade` pixels apart. Zoomed
 * out, every few decades; then each decade with 2…9 between; then 1, 2, 5 and the rest;
 * zoomed in further than that, ordinary evenly spaced values.
 */
export function logTicks(lo: number, hi: number, perDecade: number, spacing: number): AxisTicks {
  const empty: AxisTicks = { major: [], minor: [], label: () => null };
  if (![lo, hi, perDecade].every(Number.isFinite) || !(hi > lo) || !(perDecade > 0)) return empty;
  const label = (v: number) => {
    const value = 10 ** v, decade = 10 ** Math.floor(v + 1e-9);
    // Enough digits for the mantissa: 1.5 in a decade needs one place more than 2.
    const mantissa = value / decade;
    return tickLabel(value, Math.abs(mantissa - Math.round(mantissa)) > 1e-6 ? decade / 10 : decade);
  };
  const decades = (from: number, to: number) => {
    const out: number[] = [];
    for (let n = Math.ceil(from - 1e-9); n <= to + 1e-9 && out.length < 1000; n++) out.push(n);
    return out;
  };
  if (perDecade < spacing) {
    const k = DECADE_STEPS.find((d) => d * perDecade >= spacing) ?? 10 ** Math.ceil(Math.log10(spacing / perDecade));
    const major: number[] = [];
    for (let n = Math.ceil(lo / k - 1e-9) * k; n <= hi + 1e-9 && major.length < 1000; n += k) major.push(n);
    return { major, minor: perDecade >= 6 ? decades(lo, hi) : [], label, index: (v) => Math.round(v / k) };
  }
  const fit = [...MANTISSAS].reverse().find((m) => m.gap * perDecade >= spacing * 0.55);
  if (fit && !(fit === MANTISSAS[2] && fit.gap * perDecade >= spacing * 2)) {
    const major: number[] = [], minor: number[] = [];
    for (const n of decades(Math.floor(lo), hi)) {
      for (const m of fit.major) { const v = n + Math.log10(m); if (v >= lo && v <= hi) major.push(v); }
      for (const m of fit.minor) { const v = n + Math.log10(m); if (v >= lo && v <= hi) minor.push(v); }
    }
    return { major, minor, label };
  }
  // Less than a decade or so in view: evenly spaced real values, a little uneven on screen.
  const a = 10 ** lo, b = 10 ** hi;
  const st = gridStep((b - a) / ((hi - lo) * perDecade), spacing);
  return {
    major: gridValues(a, b, st.major).filter((v) => v > 0).map(Math.log10),
    minor: gridValues(a, b, st.minor).filter((v) => v > 0).map(Math.log10),
    label: (v) => tickLabel(10 ** v, st.major), index: (v) => Math.round(10 ** v / st.major),
  };
}
