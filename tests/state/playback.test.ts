import { expect, test } from "bun:test";
import { SliderPlayback } from "../../src/state/playback";
import { sliderParts } from "../../src/graph/points";
import type { ExpressionRow, Row } from "../../src/state/model";
import { boundProblem, editSliderBounds, sliderDisplay, numericValuesChanged } from "../../src/state/sliders";

const slider = (patch: Partial<ExpressionRow> = {}): ExpressionRow => ({
  id: "a", kind: "expression", latex: "a=1", playing: true,
  slider: { min: 1, max: 10, step: 1 }, color: "ink", hidden: false,
  lineStyle: "solid", lineWidth: 2, opacity: 1, ...patch,
});

test("only numeric slider motion can reuse an in-flight calculation", () => {
  const before = [slider({ playing: false }), slider({ id: "b", latex: "b=2" })];
  expect(numericValuesChanged(before, [{ ...before[0], latex: "a=3" }, before[1]])).toBe(true);
  for (const patch of [{ latex: "c=3" }, { latex: "a=x" }, { hidden: true }, { playing: true }, { slider: { min: 0, max: 4, step: 1 } }]) {
    expect(numericValuesChanged(before, [{ ...before[0], ...patch }, before[1]])).toBe(false);
  }
  expect(numericValuesChanged(before, before)).toBe(false);
  expect(numericValuesChanged(before, before.slice(1))).toBe(false);
});

test("dragging a point or a table point is numeric motion too", () => {
  const point = (latex: string) => slider({ id: "p", latex, playing: false, slider: undefined });
  const moved = (a: string, b: string) => numericValuesChanged([point(a)], [point(b)]);
  expect(moved(String.raw`A=\left(-4,-2\right)`, String.raw`A=\left(-4.38,4.41\right)`)).toBe(true);
  // Crossing an axis flips a sign; that is still the same point moving.
  expect(moved(String.raw`A=\left(1,2\right)`, String.raw`A=\left(-0.5,2\right)`)).toBe(true);
  expect(moved("y=2x", "y=2.5x")).toBe(true);
  // Structure, names and subscripts are not numbers.
  expect(moved(String.raw`A=\left(1,2\right)`, String.raw`A=\left(1,y\right)`)).toBe(false);
  expect(moved("a_{1}=3", "a_{2}=3")).toBe(false);
  expect(moved("y=x+1", "y=x-1")).toBe(false);
  const table = (values: string[]): Row => ({ id: "t", kind: "table", columns: [
    { id: "c1", latex: "x_{1}", values: ["1", "2"], color: "ink", hidden: false },
    { id: "c2", latex: "y_{1}", values, color: "ink", hidden: false }] });
  expect(numericValuesChanged([table(["3", "4"])], [table(["3.5", "-4"])])).toBe(true);
  expect(numericValuesChanged([table(["3", "4"])], [table(["3", "a"])])).toBe(false);
});

test("integer-step playback advances at 60 fps without resampling unchanged values", () => {
  const playback = new SliderPlayback();
  let rows: Row[] = [slider()];
  expect(playback.advance(rows, 1 / 60)).toBe(rows);
  for (let i = 1; i < 60; i++) rows = playback.advance(rows, 1 / 60);
  expect((rows[0] as ExpressionRow).latex).toBe("a=2");
});

test("playback follows manual edits and resets paused sliders independently", () => {
  const playback = new SliderPlayback();
  let rows: Row[] = [slider(), slider({ id: "b", latex: "b=1" })];
  for (let i = 0; i < 12; i++) rows = playback.advance(rows, 1 / 60);
  rows = [{ ...rows[0], playing: false } as ExpressionRow, rows[1]];
  rows = playback.advance(rows, 1 / 60);
  rows = [{ ...rows[0], playing: true, latex: "a=7" } as ExpressionRow, rows[1]];
  for (let i = 0; i < 10; i++) rows = playback.advance(rows, 1 / 60);
  expect((rows[0] as ExpressionRow).latex).toBe("a=7");
  expect((rows[1] as ExpressionRow).latex).toBe("b=2");
});

test("stepped playback stays inside its bounds and loops", () => {
  const playback = new SliderPlayback();
  let rows: Row[] = [slider({ latex: "a=9.8", slider: { min: 1, max: 9.8, step: 1 } })];
  rows = playback.advance(rows, 1 / 60);
  expect((rows[0] as ExpressionRow).latex).toBe("a=1");
  for (let i = 0; i < 600; i++) {
    rows = playback.advance(rows, 1 / 60);
    const value = sliderParts((rows[0] as ExpressionRow).latex)!.value;
    expect(value).toBeGreaterThanOrEqual(1);
    expect(value).toBeLessThanOrEqual(9.8);
  }
});

for (const fps of [30, 60, 120, 144]) for (const [min, max, step] of [
  [1, 10, 1], [-10, 10, 0], [0.25, 1.25, 0.2], [-0.15, 0.85, 0.1],
  [0, 1e-10, 0], [0, 1e-10, 1e-12], [0, 1e8, 0.01], [1e21, 2e21, 0],
]) test(`slider motion at ${fps} fps, bounds ${min}..${max}, step ${step}`, () => {
  const playback = new SliderPlayback(), bounds = { min, max, step };
  let rows: Row[] = [slider({ latex: `a=${min}`, slider: bounds })];
  const values: number[] = [];
  for (let i = 0; i < fps * 2; i++) {
    rows = playback.advance(rows, 1 / fps);
    const parts = sliderParts((rows[0] as ExpressionRow).latex);
    expect(parts).not.toBeNull();
    expect((rows[0] as ExpressionRow).playing).toBe(true);
    values.push(parts!.value);
    expect(parts!.value).toBeGreaterThanOrEqual(min);
    expect(parts!.value).toBeLessThanOrEqual(max);
  }
  expect(new Set(values).size).toBeGreaterThan(1);
  const expected = sliderDisplay(min + (max - min) / 3, bounds);
  expect(Math.abs(values.at(-1)! - expected)).toBeLessThanOrEqual(Math.max(step, (max - min) * 0.002));
});

test("fractional minimum defines the same step lattice for dragging and playback", () => {
  const b = { min: 0.25, max: 1.25, step: 0.2 };
  expect(sliderDisplay(0.25, b)).toBe(0.25);
  expect(sliderDisplay(0.44, b)).toBe(0.45);
  expect(sliderDisplay(0.66, b)).toBe(0.65);
});
test("a changed range resets accumulated motion", () => {
  const playback = new SliderPlayback();
  let rows: Row[] = [slider()];
  for (let i = 0; i < 12; i++) rows = playback.advance(rows, 1 / 60);
  rows = [{ ...rows[0], slider: { min: 1, max: 2, step: 1 } } as ExpressionRow];
  rows = playback.advance(rows, 1 / 60);
  expect((rows[0] as ExpressionRow).latex).toBe("a=1");
});
test("a value typed outside the configured range does not freeze playback", () => {
  const playback = new SliderPlayback();
  let rows: Row[] = [slider({ latex: "a=-100" })];
  for (let i = 0; i < 60; i++) rows = playback.advance(rows, 1 / 60);
  expect(Number((rows[0] as ExpressionRow).latex.split("=")[1])).toBeGreaterThan(1);
});
test.each([
  { min: 1, max: 1, step: 0 }, { min: 10, max: 1, step: 0 }, { min: -1, max: 1, step: -1 },
  { min: NaN, max: 1, step: 0 }, { min: -1, max: Infinity, step: 0 },
])("invalid bounds stop playback without corrupting the expression: %j", bounds => {
  const rows = new SliderPlayback().advance([slider({ slider: bounds })], 1 / 60);
  expect(rows[0]).toMatchObject({ playing: false, latex: "a=1" });
});
test("constants and nonnumeric definitions stop playback", () => {
  for (const patch of [{ noSlider: true }, { latex: "a=x" }]) {
    expect(new SliderPlayback().advance([slider(patch)], 1 / 60)[0]).toMatchObject({ playing: false });
  }
});
test.each([
  ["min", "11"], ["max", "0"], ["step", "-1"], ["step", "NaN"], ["max", "Infinity"],
  ["min", ""], ["max", " "], ["step", "text"], ["max", "2+"], ["min", "(1"],
])("invalid %s edit %s preserves the working slider", (key, text) => {
  expect(editSliderBounds({ min: 1, max: 10, step: 1 }, key as "min" | "max" | "step", text)).toBeNull();
});
test("bounds accept expressions, constants and variables", () => {
  const b = { min: 1, max: 10, step: 1 };
  expect(editSliderBounds(b, "max", "2pi")?.max).toBeCloseTo(2 * Math.PI);
  expect(editSliderBounds(b, "min", "-sqrt(2)")?.min).toBeCloseTo(-Math.SQRT2);
  expect(editSliderBounds(b, "max", "2^3+1")?.max).toBe(9);
  expect(editSliderBounds(b, "max", "3a", { a: 4 })?.max).toBe(12);
  expect(editSliderBounds(b, "step", "1/3")?.step).toBeCloseTo(1 / 3);
  expect(editSliderBounds(b, "max", "b")).toBeNull();
});
test("empty step means automatic, Unicode minus and scientific numbers are accepted", () => {
  const b = { min: 1, max: 10, step: 1 };
  expect(editSliderBounds(b, "step", "")).toEqual({ ...b, step: 0 });
  expect(editSliderBounds(b, "min", "−2")).toEqual({ ...b, min: -2 });
  expect(editSliderBounds(b, "step", "1e-8")).toEqual({ ...b, step: 1e-8 });
});
test.each([
  ["a=1e-10", "a", 1e-10], ["a=1e+21", "a", 1e21], ["a=+1", "a", 1],
  ["a_{12}=-0.25", "a_{12}", -0.25], [String.raw`\theta=2`, String.raw`\theta`, 2],
  [" a = 2 ", "a", 2],
])("numeric slider definition %s stays recognizable", (latex, name, value) => {
  expect(sliderParts(latex as string)).toEqual({ name, value });
});
test.each(["a=1e999", "a=NaN", "a=Infinity", "a=2+3", "a=x", "y=sin(x)", "a=", "a=--1"])("%s is not a finite numeric slider", latex => {
  expect(sliderParts(latex)).toBeNull();
});

test("loop playback carries overshoot across the wrap and recognizes a decimal-comma slider", () => {
  const playback = new SliderPlayback();
  const start = slider({ latex: "a=9,0", slider: { min: 0, max: 10, step: 0 }, playMode: "loop", playSpeed: 20 });
  expect(sliderParts(start.latex)).toBeNull();
  expect(sliderParts(start.latex, true)).toEqual({ name: "a", value: 9 });
  const rows = playback.advance([start], .1, true);
  expect(sliderParts((rows[0] as ExpressionRow).latex)?.value).toBe(2.33);
  expect(sliderParts((playback.advance(rows, .1, true)[0] as ExpressionRow).latex)?.value).toBe(5.67);
});

test("play modes: loop wraps, bounce turns back, once stops, forever passes the maximum", () => {
  const run = (patch: Partial<ExpressionRow>, seconds: number) => {
    const playback = new SliderPlayback();
    let rows: Row[] = [slider({ latex: "a=0", slider: { min: 0, max: 6, step: 0 }, ...patch })];
    for (let i = 0; i < seconds * 60; i++) rows = playback.advance(rows, 1 / 60);
    const row = rows[0] as ExpressionRow;
    return { value: sliderParts(row.latex)!.value, playing: row.playing };
  };
  // A sweep of the 0..6 range takes six seconds at speed 1.
  expect(run({}, 7).value).toBeCloseTo(1, 1);
  expect(run({ playMode: "bounce" }, 7).value).toBeCloseTo(5, 1);
  expect(run({ playMode: "bounce" }, 13).value).toBeCloseTo(1, 1);
  expect(run({ playMode: "once" }, 7)).toEqual({ value: 6, playing: false });
  expect(run({ playMode: "forever" }, 9).value).toBeCloseTo(9, 1);
  expect(run({ playSpeed: 2 }, 2).value).toBeCloseTo(4, 1);
  expect(run({ playSpeed: 0.5 }, 4).value).toBeCloseTo(2, 1);
});

test("playing once again from the maximum starts over", () => {
  const playback = new SliderPlayback();
  let rows: Row[] = [slider({ latex: "a=6", slider: { min: 0, max: 6, step: 0 }, playMode: "once" })];
  for (let i = 0; i < 60; i++) rows = playback.advance(rows, 1 / 60);
  expect(sliderParts((rows[0] as ExpressionRow).latex)!.value).toBeCloseTo(1, 1);
});


test("off-grid maxima clamp to the last step and play-once can restart from it", () => {
  expect(sliderDisplay(10, { min: 0, max: 10, step: 6 })).toBe(6);
  expect(sliderDisplay(1.8e-110, { min: 1e-110, max: 2e-110, step: 1e-111 })).toBe(1.8e-110);
  const playback = new SliderPlayback();
  let [row] = playback.advance([slider({
    latex: "a=8", slider: { min: 0, max: 10, step: 3 }, playMode: "once", playSpeed: 20,
  })], 0.1);
  expect(row).toMatchObject({ playing: false, latex: "a=9" });
  [row] = playback.advance([{ ...row, playing: true } as ExpressionRow], 0.01);
  expect(row).toMatchObject({ playing: true, latex: "a=0" });
});

test("a ticker or action writing constant lists and points is numeric motion too", () => {
  const row = (latex: string): ExpressionRow => ({ ...slider({ playing: false, slider: undefined }), id: "w", latex });
  const before = [row("\\theta_{c}=\\left[1,-2.5,3e-7\\right]"), row("P=(1,2)")];
  expect(numericValuesChanged(before, [row("\\theta_{c}=\\left[0.5,-2,4e-7\\right]"), before[1]])).toBe(true);
  expect(numericValuesChanged(before, [before[0], row("P=(3,-2)")])).toBe(true);
  for (const latex of ["\\theta_{c}=\\left[1,a\\right]", "\\theta_{d}=\\left[1\\right]", "\\theta_{c}=\\sin(2)", "\\theta_{c}=e"]) {
    expect(numericValuesChanged(before, [row(latex), before[1]])).toBe(false);
  }
});

test("dragged and played values carry no floating-point noise", () => {
  for (const b of [{ min: -10, max: 10, step: 0.02 }, { min: -5, max: 5, step: 0.1 }, { min: -10, max: 10, step: 0 }]) {
    for (let i = 0; i <= 1000; i++) {
      expect(String(sliderDisplay(b.min + (i / 1000) * (b.max - b.min), b)).length).toBeLessThanOrEqual(5);
    }
  }
  expect(sliderDisplay(1e-17, { min: -10, max: 10, step: 0.02 })).toBe(0);
  // An automatic step rounds, but the ends stay exact.
  const turn = { min: -Math.PI, max: 2 * Math.PI, step: 0 };
  expect([sliderDisplay(-9, turn), sliderDisplay(1.23456, turn), sliderDisplay(9, turn)]).toEqual([-Math.PI, 1.235, 2 * Math.PI]);
  const playback = new SliderPlayback();
  let rows: Row[] = [slider({ latex: "a=1", slider: { min: -10, max: 10, step: 0 } })];
  for (let i = 0; i < 200; i++) {
    rows = playback.advance(rows, 1 / 60);
    expect((rows[0] as ExpressionRow).latex).toMatch(/^a=-?\d+(\.\d{1,2})?$/);
  }
});

test("a step longer than the range is refused, and one already saved plays as automatic", () => {
  expect(boundProblem({ min: -10, max: 10, step: 100 }, "step")).toContain("longer");
  expect(boundProblem({ min: 0, max: 3, step: 5 }, "max")).toContain("Change the step first");
  expect(boundProblem({ min: 0.4, max: 0.7, step: 0.3 }, "step")).toBeNull();
  expect(boundProblem({ min: 5, max: 1, step: 0 }, "min")).toContain("below the maximum");
  const [row] = new SliderPlayback().advance([slider({ slider: { min: -10, max: 10, step: 100 } })], 0.1);
  expect(row).toMatchObject({ playing: true, latex: "a=1.33" });
});
