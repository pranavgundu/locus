// The per-frame loops behind the ticker and playing sliders, for the app and for embeds.
import { useEffect } from "react";
import { useGraph } from "../state/store";
import { SliderPlayback } from "../state/playback";
import { engine } from "./backend";
import { runSource } from "./actions";

/** A playing ticker runs its action on each display frame, but no sooner than its interval
 *  after the last run started, and never while the last run is still going. */
export function useTicker() {
  const running = useGraph((s) => s.tickerRunning && s.settings.ticker !== null);
  useEffect(() => {
    if (!running) return;
    let frame = 0, busy = false, lastStart = -Infinity, stopped = false, generation = 0;
    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      const { settings } = useGraph.getState();
      if (busy || !settings.ticker?.trim() || now - lastStart < Math.max(0, settings.tickerInterval)) return;
      const revision = generation;
      const current = () => {
        const s = useGraph.getState();
        return !stopped && s.tickerRunning && generation === revision;
      };
      busy = true;
      lastStart = now;
      engine<string>({ operation: "latex_source", latex: settings.ticker })
        .then((source) => { if (current()) return runSource(source, false, current); })
        .catch((err) => {
          if (current()) useGraph.setState({ tickerRunning: false, tickerError: err instanceof Error ? err.message : String(err) });
        })
        .finally(() => { busy = false; });
    };
    useGraph.setState({ tickerError: null });
    frame = requestAnimationFrame(tick);
    const unsubscribe = useGraph.subscribe((s, previous) => {
      if (s.tickerRunning !== previous.tickerRunning || s.settings.ticker !== previous.settings.ticker) generation++;
    });
    return () => { stopped = true; unsubscribe(); cancelAnimationFrame(frame); };
  }, [running]);
}

/** Playing sliders sweep their range and loop. Playback is not an undoable edit. */
export function useSliderPlayback() {
  const playing = useGraph((s) => s.rows.some((r) => r.kind === "expression" && r.playing));
  useEffect(() => {
    if (!playing) return;
    let last = performance.now(), frame = 0;
    const playback = new SliderPlayback();
    const tick = (now: number) => {
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      useGraph.setState((s) => ({
        rows: playback.advance(s.rows, dt, s.settings.decimalComma),
      }));
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [playing]);
}
