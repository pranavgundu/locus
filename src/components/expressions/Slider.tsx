import { useRef, useState } from "react";
import { formatSliderBound } from "../../lib/format";
import { Icon, IconButton, Range, Tip } from "../ui";
import { useGraph } from "../../state/store";
import { evaluateNumericInput } from "../../engine/numbers";
import { sliderParts } from "../../graph/points";
import { css } from "../../graph/colors";
import { readDecimalComma } from "../../engine/document";
import { evaluateExpression } from "../../lib/expr";
import { boundProblem, sliderDisplay, validSliderBounds, workingBounds } from "../../state/sliders";
import { DEFAULT_SLIDER, type ExpressionRow, type GraphSettings, type Row, type SliderBounds } from "../../state/model";
import { BoundInput } from "./Bound";

/** Play starts every selected slider together, so paired parameters move in step. Starting is one undo step, back to
 *  the values before; the motion and the pause are not edits. */
function togglePlay(row: ExpressionRow) {
  const s = useGraph.getState();
  const group = s.selection.includes(row.id) ? s.selection : [row.id];
  const playing = !row.playing;
  const change = (st: { rows: Row[]; settings: GraphSettings }) => ({ rows: st.rows.map((r) => (group.includes(r.id) && r.kind === "expression" && sliderParts(r.latex, st.settings.decimalComma) && !r.noSlider ? { ...r, playing } : r)) });
  if (playing) s.commit(change); else useGraph.setState(change);
}

/** Bounds that read the same in any angle mode are worked out on the spot, so an undo right after cannot come between. */
const immediate = (text: string, scope: Record<string, number>) =>
  /sin|cos|tan|[a-z]\s*\(|\/\s*[\d.]+\s*[a-zπ(]/i.test(text) ? null : evaluateExpression(text, scope);

export function SliderControl({ row, name, value }: { row: ExpressionRow; name: string; value: number }) {
  const settings = useGraph((s) => s.settings);
  const b = workingBounds(row.slider ?? DEFAULT_SLIDER);
  const [problem, setProblem] = useState<string | null>(null);
  const min = Math.min(b.min, value), max = Math.max(b.max, value);
  const step = b.step || (max - min) / 1000;
  const set = (v: number) => {
    useGraph.getState().updateRow(row.id, { latex: `${name}=${sliderDisplay(v, { min, max, step: b.step })}` }, `slide:${row.id}`);
  };
  const revision = useRef({ min: 0, max: 0, step: 0 });
  const bound = (key: "min" | "max" | "step") => async (text: string) => {
    const id = ++revision.current[key];
    setProblem(null);
    if (!text.trim() && key !== "step") return;
    const scope: Record<string, number> = {};
    for (const r of useGraph.getState().rows) {
      const parts = r.kind === "expression" && r.id !== row.id ? sliderParts(r.latex, settings.decimalComma) : null;
      if (parts) scope[parts.name] = parts.value;
    }
    const typed = settings.decimalComma ? readDecimalComma(text) : text;
    const { past } = useGraph.getState();
    const next = !typed.trim() ? 0 : immediate(typed, scope) ?? await evaluateNumericInput(typed, settings, scope);
    if (id !== revision.current[key]) return;
    if (next === null) { setProblem(`“${text.trim()}” is not a number.`); return; }
    const state = useGraph.getState();
    // Undo was pressed while the engine worked this out: the edit it belonged to is gone.
    if (state.future.length && state.past !== past) return;
    const live = state.rows.find(r => r.id === row.id);
    const current = live?.kind === "expression" ? sliderParts(live.latex, state.settings.decimalComma) : null;
    if (live?.kind !== "expression" || current?.name !== name) return;
    // A value typed past an end stretches that end on screen, so the bound opposite counts as the one shown.
    const stored = live.slider ?? DEFAULT_SLIDER;
    const slider: SliderBounds = { ...stored, [key]: next };
    if (key === "min" && next >= stored.max) slider.max = Math.max(stored.max, current.value);
    if (key === "max" && next <= stored.min) slider.min = Math.min(stored.min, current.value);
    const wrong = boundProblem(slider, key);
    setProblem(wrong);
    if (wrong || !validSliderBounds(slider)) return;
    const outside = (key === "min" && current.value < next) || (key === "max" && current.value > next);
    state.updateRow(row.id, { slider, ...(outside && { latex: `${name}=${sliderDisplay(next, slider)}` }) });
  };
  return (
    <div className="mb-1 mt-0.5">
      <div className="flex items-center gap-2">
        <Tip label={row.playing ? "Pause" : "Play"}>
          <IconButton label={`${row.playing ? "Pause" : "Play"} ${name.replace(/[\\{}]/g, "")}`} className="h-6 w-6" onClick={() => togglePlay(row)}>
            <Icon name={row.playing ? "pause" : "play"} className="h-3.5 w-3.5" />
          </IconButton>
        </Tip>
        <Range label={`Slider ${name}`} value={value} min={min} max={max} step={step} onChange={set} color={css(row.color)} />
      </div>
      <div className="ml-8 mt-0.5 flex justify-between text-[0.8125rem] text-muted">
        <BoundInput value={formatSliderBound(min, settings)} editValue={formatSliderBound(min, settings, true)} onCommit={bound("min")} label="Slider minimum" />
        <span className="flex items-center gap-1"><span className="italic">step</span>
          <BoundInput value={b.step ? formatSliderBound(b.step, settings) : ""} editValue={b.step ? formatSliderBound(b.step, settings, true) : ""} placeholder="auto" onCommit={bound("step")} label="Slider step" />
        </span>
        <BoundInput value={formatSliderBound(max, settings)} editValue={formatSliderBound(max, settings, true)} onCommit={bound("max")} label="Slider maximum" align="right" />
      </div>
      {problem && <div role="alert" className="ml-8 text-[0.8125rem] italic text-accent">{problem}</div>}
    </div>
  );
}
