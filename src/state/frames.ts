import { sliderParts } from "../graph/points";
import type { ExpressionRow, Row } from "./model";
import { SLIDER_SWEEP_SECONDS, SliderPlayback } from "./playback";
import { validSliderBounds } from "./sliders";
import { DEFAULT_SLIDER } from "./model";

/** Limits of one animation export: the frame rate playback itself supports (its step is capped at 0.1 s), and a frame budget. */
export const MIN_FPS = 10, MAX_FPS = 60, MAX_FRAMES = 900, MAX_SECONDS = 30;

/** Rows that can be animated: a definition like `a=2` that is shown as a slider. */
export function animatableSliders(rows: Row[], decimalComma = false): ExpressionRow[] {
  return rows.filter((row): row is ExpressionRow => row.kind === "expression" && !row.noSlider && !!sliderParts(row.latex, decimalComma) && validSliderBounds(row.slider ?? DEFAULT_SLIDER));
}

/** One pass of the slider's motion: a sweep, or a back-and-forth for bounce. */
export function defaultSeconds(row: ExpressionRow): number {
  const speed = row.playSpeed && row.playSpeed > 0 ? row.playSpeed : 1;
  const sweep = SLIDER_SWEEP_SECONDS / speed;
  return Math.min(MAX_SECONDS, Math.max(1, row.playMode === "bounce" ? 2 * sweep : sweep));
}

export type FramePlan = { fps: number; seconds: number; latex: string[] };

/** The slider's value at each frame, stepping `SliderPlayback` by `1 / fps` exactly as live playback would,
 *  so the file shows the motion the screen does. The first frame is the slider as it stands. */
export function planFrames(rows: Row[], id: string, fps: number, seconds: number, decimalComma = false): FramePlan | null {
  const row = rows.find(r => r.id === id);
  if (!row || row.kind !== "expression" || !sliderParts(row.latex, decimalComma)) return null;
  fps = Math.round(Math.min(MAX_FPS, Math.max(MIN_FPS, Number.isFinite(fps) ? fps : 30)));
  seconds = Math.min(MAX_SECONDS, Math.max(1 / fps, Number.isFinite(seconds) ? seconds : defaultSeconds(row)));
  const count = Math.min(MAX_FRAMES, Math.max(1, Math.round(seconds * fps)));
  const playback = new SliderPlayback();
  // Only this slider moves, whatever else is playing on screen.
  let current: Row[] = rows.map(r => r.id === id ? { ...r, playing: true } : r.kind === "expression" && r.playing ? { ...r, playing: false } : r);
  const latex = [row.latex];
  while (latex.length < count) {
    current = playback.advance(current, 1 / fps, decimalComma);
    latex.push((current.find(r => r.id === id) as ExpressionRow).latex);
  }
  return { fps, seconds: count / fps, latex };
}
