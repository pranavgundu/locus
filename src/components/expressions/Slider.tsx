import { useRef } from "react";
import { formatSliderBound } from "../../lib/format";
import { Icon, IconButton, Range, Tip } from "../ui";
import { useGraph } from "../../state/store";
import { evaluateNumericInput } from "../../engine/numbers";
import { sliderParts } from "../../graph/points";
import { css } from "../../graph/colors";
import { sliderDisplay, validSliderBounds } from "../../state/sliders";
import { DEFAULT_SLIDER, type ExpressionRow } from "../../state/model";
import { BoundInput } from "./Bound";

/** Play starts every selected slider together, so paired parameters move in step. */
function togglePlay(row: ExpressionRow) {
  const s = useGraph.getState();
  const group = s.selection.includes(row.id) ? s.selection : [row.id];
  const playing = !row.playing;
  s.commit((st) => ({ rows: st.rows.map((r) => (group.includes(r.id) && r.kind === "expression" && sliderParts(r.latex, st.settings.decimalComma) && !r.noSlider ? { ...r, playing } : r)) }));
}

export function SliderControl({ row, name, value }: { row: ExpressionRow; name: string; value: number }) {
  const settings = useGraph((s) => s.settings);
  const b = row.slider ?? DEFAULT_SLIDER;
  const min = Math.min(b.min, value), max = Math.max(b.max, value);
  const step = b.step || (max - min) / 1000;
  const set = (v: number) => {
    useGraph.getState().updateRow(row.id, { latex: `${name}=${sliderDisplay(v, { min, max, step })}` }, `slide:${row.id}`);
  };
  const revision = useRef({ min: 0, max: 0, step: 0 });
  const bound = (key: "min" | "max" | "step") => async (text: string) => {
    const id = ++revision.current[key];
    if (!text.trim() && key !== "step") return;
    const scope: Record<string, number> = {};
    for (const r of useGraph.getState().rows) {
      const parts = r.kind === "expression" && r.id !== row.id ? sliderParts(r.latex, settings.decimalComma) : null;
      if (parts) scope[parts.name] = parts.value;
    }
    const next = text.trim() ? await evaluateNumericInput(text, settings, scope) : 0;
    if (next === null || id !== revision.current[key]) return;
    const state = useGraph.getState();
    const live = state.rows.find(r => r.id === row.id);
    if (live?.kind !== "expression" || sliderParts(live.latex, state.settings.decimalComma)?.name !== name) return;
    const slider = { ...(live.slider ?? DEFAULT_SLIDER), [key]: next };
    if (validSliderBounds(slider)) state.updateRow(row.id, { slider });
  };
  return (
    <div className="mb-1 mt-0.5">
      <div className="flex items-center gap-2">
        <Tip label={row.playing ? "Pause" : "Play"}>
          <IconButton label={row.playing ? "Pause" : "Play"} className="h-6 w-6" onClick={() => togglePlay(row)}>
            <Icon name={row.playing ? "pause" : "play"} className="h-3.5 w-3.5" />
          </IconButton>
        </Tip>
        <Range label={`Slider ${name}`} value={value} min={min} max={max} step={step} onChange={set} color={css(row.color)} />
      </div>
      <div className="ml-8 mt-0.5 flex justify-between text-[13px] text-muted">
        <BoundInput value={formatSliderBound(min, settings)} editValue={formatSliderBound(min, settings, true)} onCommit={bound("min")} label="Slider minimum" />
        <span className="flex items-center gap-1"><span className="italic">step</span>
          <BoundInput value={b.step ? formatSliderBound(b.step, settings) : ""} editValue={b.step ? formatSliderBound(b.step, settings, true) : ""} placeholder="auto" onCommit={bound("step")} label="Slider step" />
        </span>
        <BoundInput value={formatSliderBound(max, settings)} editValue={formatSliderBound(max, settings, true)} onCommit={bound("max")} label="Slider maximum" align="right" />
      </div>
    </div>
  );
}
