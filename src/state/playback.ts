import { sliderParts } from "../graph/points";
import { DEFAULT_SLIDER, type PlayMode, type Row } from "./model";
import { sliderDisplay, validSliderBounds, workingBounds } from "./sliders";

/** Duration of a full sweep from minimum to maximum at speed 1. */
export const SLIDER_SWEEP_SECONDS = 6;

/** Retain motion between display steps, including across frames with no visible change. */
export class SliderPlayback {
  private positions = new Map<string, { value: number; latex: string; bounds: string; mode: PlayMode; direction: 1 | -1 }>();

  advance(rows: Row[], dt: number, decimalComma = false): Row[] {
    const live = new Set<string>();
    const next = rows.map((row): Row => {
      if (row.kind !== "expression" || !row.playing) return row;
      if (row.noSlider) return { ...row, playing: false };
      const parts = sliderParts(row.latex, decimalComma);
      if (!parts) return { ...row, playing: false };
      const b = workingBounds(row.slider ?? DEFAULT_SLIDER);
      if (!validSliderBounds(b) || !Number.isFinite(dt)) return { ...row, playing: false };
      const mode = row.playMode ?? "loop";
      const speed = row.playSpeed && row.playSpeed > 0 ? row.playSpeed : 1;
      const bounds = JSON.stringify(b);
      const previous = this.positions.get(row.id);
      const resumed = previous?.latex === row.latex && previous.bounds === bounds && previous.mode === mode;
      // Playing once again from the end starts over.
      const start = resumed ? previous.value : mode === "once" && parts.value >= sliderDisplay(b.max, b) ? b.min : parts.value;
      let direction = resumed ? previous.direction : 1;
      const span = b.max - b.min;
      const step = (span / SLIDER_SWEEP_SECONDS) * speed * Math.min(0.1, Math.max(0, dt));
      const origin = Math.max(b.min, mode === "forever" ? start : Math.min(b.max, start));
      let value = origin + direction * step;
      let playing = true;
      if (mode === "loop" && value > b.max) {
        const overshoot = step - (b.max - origin);
        value = Number.isFinite(overshoot) ? b.min + (overshoot % span) : b.min;
      }
      else if (mode === "once" && value >= b.max) { value = b.max; playing = false; }
      else if (mode === "bounce") {
        if (value > b.max) { value = Math.max(b.min, 2 * b.max - value); direction = -1; }
        else if (value < b.min) { value = Math.min(b.max, 2 * b.min - value); direction = 1; }
      }
      // Counting forever goes past the maximum; the display rounds to the step as usual.
      const display = mode === "forever" ? { ...b, max: Math.max(b.max, value) } : b;
      const latex = `${parts.name}=${sliderDisplay(value, display)}`;
      if (playing) {
        this.positions.set(row.id, { value, latex, bounds, mode, direction });
        live.add(row.id);
      }
      return latex === row.latex && playing ? row : { ...row, latex, playing };
    });
    for (const id of this.positions.keys()) if (!live.has(id)) this.positions.delete(id);
    return next.every((row, i) => row === rows[i]) ? rows : next;
  }
}
