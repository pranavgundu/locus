import { describe, expect, test } from "bun:test";
import { advanceSlider, syncPairedPlayback, unlinkSliderPair, validSavedNotebook } from "../../src/lib/notebook";
import type { Item, Settings } from "../../src/lib/types";

const settings: Settings = {
  grid: true, minorGrid: true, axisNumbers: true, xAxis: true, yAxis: true, arrows: false,
  xLabel: "", yLabel: "", angleMode: "radians", complexMode: false, projector: false,
  trace: true, piAxis: false, xScale: "linear", yScale: "linear", symlogConstant: 1,
  powerExponent: 2, xTickStep: 0, yTickStep: 0, pointPrecision: 6,
  cameraAzimuth: 45, cameraElevation: 35.264,
};
const item = (id: string, patch: Partial<Item> = {}): Item => ({
  id, kind: "expression", latex: `${id}=1`, color: "#000", hidden: false,
  lineStyle: "solid", lineWidth: 2, fillOpacity: 0.25, pointStyle: "filled", pointSize: 4,
  ...patch,
});
const slider = (playing = false) => ({ min: -10, max: 10, step: 0, playing, mode: "loop" as const, speed: 1, direction: 1 as const });
const saved = (items = [item("a")]) => ({ title: "Test", items, settings, view: null });

describe("notebook persistence and playback helpers", () => {
  test("accepts normalized documents and rejects malformed nested data without throwing", () => {
    expect(validSavedNotebook(saved())).toBe(true);
    expect(validSavedNotebook({ ...saved(), view: undefined })).toBe(true);
    expect(validSavedNotebook({ ...saved(), items: [{ ...item("a"), slider: null }] })).toBe(false);
    expect(validSavedNotebook({ ...saved(), items: [item("a"), item("a")] })).toBe(false);
    expect(validSavedNotebook({ ...saved(), settings: { ...settings, xScale: "broken" } })).toBe(false);
    expect(validSavedNotebook(null)).toBe(false);
  });

  test("paired sliders start and pause together while retaining their own speed and ranges", () => {
    const a = item("a", { sliderPair: "b", slider: { ...slider(), speed: 0.5 } });
    const b = item("b", { sliderPair: "a", slider: { ...slider(), speed: 2, min: 0, max: 100 } });
    const started = syncPairedPlayback([a, b], "a", true);
    expect(started.map(i => i.slider?.playing)).toEqual([true, true]);
    expect(started.map(i => i.slider?.speed)).toEqual([0.5, 2]);
    expect(started[1].slider?.max).toBe(100);
    const stopped = syncPairedPlayback(started, "b", false);
    expect(stopped.every(i => !i.slider?.playing)).toBe(true);
    expect(unlinkSliderPair(stopped, "a").map(i => i.sliderPair)).toEqual([undefined, undefined]);
  });

  test("continuous slider state advances across coarse display steps at low speed", () => {
    const s = { ...slider(true), min: 0, max: 100, step: 10, speed: 0.001 };
    let value = 0;
    let displayed = 0;
    for (let i = 0; i < 25_000; i++) {
      const next = advanceSlider(value, s, 1 / 60);
      value = next.value;
      displayed = next.displayed;
    }
    expect(value).toBeGreaterThan(0);
    expect(displayed).toBeGreaterThan(0);
  });
});

describe("slider loop direction", () => {
  test("a reversed loop wraps to the maximum and keeps its direction", () => {
    const s = { ...slider(true), min: 0, max: 100, step: 0, speed: 1, mode: "loop" as const, direction: -1 as const };
    const next = advanceSlider(0, s, 0.05);
    expect(next.value).toBe(100);
    expect(next.direction).toBe(-1);
  });
});
