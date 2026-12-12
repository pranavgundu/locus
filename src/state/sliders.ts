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
          return column === old || (column.id === old.id && column.latex === old.latex && column.color === old.color && column.hidden === old.hidden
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

/** Invalid or unfinished bound edits leave the working slider intact. */
export function editSliderBounds(bounds: SliderBounds, key: keyof SliderBounds, text: string, scope?: Record<string, number>): SliderBounds | null {
  if (!text.trim() && key !== "step") return null;
  const value = text.trim() ? evaluateExpression(text, scope) : 0;
  if (value === null) return null;
  const next = { ...bounds, [key]: value };
  return validSliderBounds(next) ? next : null;
}

/** Match the HTML range input: steps begin at the minimum. */
export function sliderDisplay(value: number, b: SliderBounds): number {
  const clamped = Math.min(b.max, Math.max(b.min, value));
  if (!b.step) return clamped;
  const steps = (b.max - b.min) / b.step;
  const index = (clamped - b.min) / b.step;
  // At this resolution neighboring steps are indistinguishable in binary64.
  if (index >= Number.MAX_SAFE_INTEGER) return clamped;
  const maxIndex = Math.floor(steps + Math.min(0.25, 2 * Number.EPSILON * steps));
  const snapped = b.min + Math.min(maxIndex, Math.round(index)) * b.step;
  // Remove common decimal artifacts while retaining precision for small ranges
  // and steps that affect only the last digits of a large value.
  const digits = Math.max(1, Math.ceil(Math.log10(Math.max(Math.abs(snapped), b.step)) - Math.log10(b.step)) + 2);
  const clean = Number(snapped.toPrecision(Math.min(17, digits)));
  const rounded = Math.abs(clean - snapped) <= 2 * Number.EPSILON * Math.abs(snapped) ? clean : snapped;
  return Math.min(b.max, Math.max(b.min, rounded));
}
