import { sliderParts } from "../graph/points";
import type { Launch } from "../lib/present";
import { setPresenting } from "./present";
import { useGraph } from "./store";

/** Start every slider playing, as the play buttons do but without an undo step. Returns how many started. */
export function playAllSliders(): number {
  let started = 0;
  useGraph.setState((s) => ({
    rows: s.rows.map((r) => {
      if (r.kind !== "expression" || r.noSlider || r.playing || !sliderParts(r.latex, s.settings.decimalComma)) return r;
      started++;
      return { ...r, playing: true };
    }),
  }));
  return started;
}

/** What the address asked for, once the graph it opens is in place. */
export function applyLaunch(launch: Launch) {
  if (launch.present) setPresenting(true);
  if (launch.play) playAllSliders();
}
