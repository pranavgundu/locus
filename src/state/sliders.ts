import type { Row, SliderBounds } from "./model";
import { evaluateExpression } from "../lib/expr";

/** A row's LaTeX with its numbers (and their signs) blanked: two rows with the same shape
 *  differ only in their numbers, as a slider, a dragged point or a played value does. */
// Subscripts belong to names (a_{1} is not a_{2}), so they are kept whole.
const NUMERAL = /(_\{[^{}]*\}|_[A-Za-z0-9])|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/g;
const shape = (latex: string) => latex.replace(NUMERAL, (_numeral, subscript?: string) => subscript ?? "#").replace(/(^|[=(,[{]|\\left\(|\\left\[)\s*-\s*#/g, "$1#");
const isNumber = (text: string) => /^\s*[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?\s*$/.test(text);

/** Numeric parameter motion (a slider, playback, dragging a point or a table point) can
 *  finish its current sample before taking the latest values. Any other edit cannot. */
export function numericValuesChanged(before: Row[], after: Row[]): boolean {
  return before.length === after.length && before.some((row, i) => row !== after[i]) && after.every((row, i) => {
    const previous = before[i];
    if (row === previous) return true;
    if (row.kind === "expression" && previous.kind === "expression") {
      return row.latex !== previous.latex && shape(row.latex) === shape(previous.latex)
        && Object.keys({ ...previous, ...row }).every(key => key === "latex"
          || previous[key as keyof typeof previous] === row[key as keyof typeof row]);
    }
    if (row.kind === "table" && previous.kind === "table") {
      return row.columns.length === previous.columns.length
        && Object.keys({ ...previous, ...row }).every(key => key === "columns" || previous[key as keyof typeof previous] === row[key as keyof typeof row])
        && row.columns.every((column, c) => {
          const old = previous.columns[c];
          return column === old || (Object.keys({ ...old, ...column }).every(key => key === "values" || column[key as keyof typeof column] === old[key as keyof typeof old])
            && column.values.length === old.values.length
            && column.values.every((v, k) => v === old.values[k] || (isNumber(v) && isNumber(old.values[k]))));
        });
    }
    return false;
  });
}

export function validSliderBounds(b: SliderBounds): boolean {
  return [b.min, b.max, b.step].every(Number.isFinite) && b.min < b.max && Number.isFinite(b.max - b.min) && b.step >= 0;
}

/** A step longer than the range leaves only the minimum to stand on. */
const stepFits = (b: SliderBounds) => b.step <= (b.max - b.min) * (1 + 1e-12);

/** The bounds a slider moves in: a step that does not fit the range (an imported graph can carry one) counts as automatic. */
export const workingBounds = (b: SliderBounds): SliderBounds => stepFits(b) ? b : { ...b, step: 0 };

/** Why an edited bound cannot be used, or null when it can. */
export function boundProblem(b: SliderBounds, key: keyof SliderBounds): string | null {
  if (b.step < 0) return "The step has to be positive.";
  if (!(b.min < b.max)) return key === "max" ? "The maximum has to be above the minimum." : "The minimum has to be below the maximum.";
  if (!validSliderBounds(b)) return "That number is too large for a slider.";
  if (!stepFits(b)) return key === "step" ? "The step is longer than the whole range." : "That range is shorter than the step. Change the step first.";
  return null;
}

/** Invalid or unfinished bound edits leave the working slider intact. */
export function editSliderBounds(bounds: SliderBounds, key: keyof SliderBounds, text: string, scope?: Record<string, number>): SliderBounds | null {
  if (!text.trim() && key !== "step") return null;
  const value = text.trim() ? evaluateExpression(text, scope) : 0;
  if (value === null) return null;
  const next = { ...bounds, [key]: value };
  return boundProblem(next, key) === null ? next : null;
}

/** An automatic step keeps the decimal place that gives at least a thousand stops across the range. */
function automatic(value: number, b: SliderBounds): number {
  const place = Math.floor(Math.log10((b.max - b.min) / 1000)), unit = Number(`1e${place}`);
  if (!(unit > 0)) return value;
  // The ends are kept exactly, so a slider up to 2π reaches 2π.
  if (Math.abs(value - b.max) <= unit / 2) return b.max;
  if (Math.abs(value - b.min) <= unit / 2) return b.min;
  const digits = value === 0 ? 0 : Math.floor(Math.log10(Math.abs(value))) - place + 1;
  if (digits < 1) return Math.round(value / unit) * unit || 0;
  return digits > 17 ? value : Number(value.toPrecision(digits));
}

/** Match the HTML range input: steps begin at the minimum. */
export function sliderDisplay(value: number, b: SliderBounds): number {
  const clamped = Math.min(b.max, Math.max(b.min, value));
  if (!b.step) return automatic(clamped, b);
  const steps = (b.max - b.min) / b.step;
  const index = (clamped - b.min) / b.step;
  // At this resolution neighboring steps are indistinguishable in binary64.
  if (index >= Number.MAX_SAFE_INTEGER) return clamped;
  const maxIndex = Math.floor(steps + Math.min(0.25, 2 * Number.EPSILON * steps));
  const snapped = b.min + Math.min(maxIndex, Math.round(index)) * b.step;
  // Remove common decimal artifacts while retaining precision for small ranges
  // and steps that affect only the last digits of a large value.
  const digits = Math.max(1, Math.ceil(Math.log10(Math.max(Math.abs(snapped), b.step)) - Math.log10(b.step)) + 2);
  // The rounding error comes from the larger bound, not from the result: -10 + 476 * 0.02 is off by an ulp of 10.
  const noise = 2 * Number.EPSILON * Math.max(Math.abs(b.min), Math.abs(b.max), Math.abs(snapped));
  const clean = Math.abs(snapped) <= noise ? 0 : Number(snapped.toPrecision(Math.min(17, digits)));
  const rounded = Math.abs(clean - snapped) <= noise ? clean : snapped;
  return Math.min(b.max, Math.max(b.min, rounded));
}
