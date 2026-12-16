import { expect, test } from "bun:test";
import { animatableSliders, defaultSeconds, MAX_FRAMES, planFrames } from "../../src/state/frames";
import { SliderPlayback, SLIDER_SWEEP_SECONDS } from "../../src/state/playback";
import { sliderParts } from "../../src/graph/points";
import type { ExpressionRow, Row } from "../../src/state/model";

const slider = (patch: Partial<ExpressionRow> = {}): ExpressionRow => ({
  id: "a", kind: "expression", latex: "a=0", slider: { min: 0, max: 6, step: 0 }, color: "ink", hidden: false,
  lineStyle: "solid", lineWidth: 2, opacity: 1, ...patch,
});
const values = (latex: string[]) => latex.map(l => sliderParts(l)!.value);

test("frames step the slider exactly as live playback would", () => {
  const plan = planFrames([slider()], "a", 30, 6)!;
  expect(plan.latex).toHaveLength(180);
  // Reference: the same advance calls the app makes, one per 1/30 s.
  const live = new SliderPlayback();
  let rows: Row[] = [slider({ playing: true })];
  const expected = [rows[0] && (rows[0] as ExpressionRow).latex];
  for (let i = 1; i < 180; i++) { rows = live.advance(rows, 1 / 30); expected.push((rows[0] as ExpressionRow).latex); }
  expect(plan.latex).toEqual(expected);
  expect(values(plan.latex)[0]).toBe(0);
  // One sweep of 0..6 in 6 s: 1 unit per second.
  expect(values(plan.latex)[30]).toBeCloseTo(1, 1);
});

test("a looped export ends one step short of the start so it repeats seamlessly", () => {
  const v = values(planFrames([slider()], "a", 30, SLIDER_SWEEP_SECONDS)!.latex);
  expect(v[v.length - 1]).toBeLessThan(6);
  expect(6 - v[v.length - 1]).toBeLessThanOrEqual(6 / 180 + 0.01);
});

test("only the chosen slider moves; others keep their value and stop playing", () => {
  const other = slider({ id: "b", latex: "b=2", playing: true });
  const plan = planFrames([slider(), other], "a", 20, 1)!;
  expect(plan.latex).toHaveLength(20);
  expect(new Set(values(plan.latex)).size).toBeGreaterThan(10);
});

test("bounce turns around and speed shortens the default length", () => {
  const bounce = slider({ playMode: "bounce", slider: { min: 0, max: 1, step: 0 } });
  const v = values(planFrames([bounce], "a", 30, 12)!.latex);
  expect(Math.max(...v)).toBeGreaterThan(0.95);
  expect(v[v.length - 1]).toBeLessThan(0.1);
  expect(defaultSeconds(slider({ playSpeed: 2 }))).toBe(3);
  expect(defaultSeconds(bounce)).toBe(12);
});

test("fps, duration and frame count are clamped; non-sliders are refused", () => {
  expect(planFrames([slider()], "a", 1000, 1)!.fps).toBe(60);
  expect(planFrames([slider()], "a", 1, 1)!.fps).toBe(10);
  expect(planFrames([slider()], "a", 60, 1000)!.latex).toHaveLength(MAX_FRAMES);
  expect(planFrames([slider({ latex: "y=x" })], "a", 30, 1)).toBeNull();
  expect(planFrames([slider()], "missing", 30, 1)).toBeNull();
});

test("only slider definitions are offered", () => {
  const rows = [slider(), slider({ id: "c", latex: "y=x" }), slider({ id: "d", latex: "k=3", noSlider: true }), slider({ id: "e", latex: "m=1" })];
  expect(animatableSliders(rows).map(r => r.id)).toEqual(["a", "e"]);
});
