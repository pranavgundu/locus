import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useGraph } from "../state/store";
import { fitAspect } from "../graph/aspect";
import { Check, Popover, PopoverContent, PopoverTrigger, Range, Segmented, Tip } from "./ui";
import { evaluateNumericInput } from "../engine/numbers";
import { parseTickStep, tickStepFits } from "../graph/ticks";
import { convertView, logAxes, realValue, squareUnits, viewValue } from "../graph/axes";
import { DEFAULT_PERSPECTIVE, DEFAULT_SETTINGS, GRID_SPACING, validView, type GraphSettings, type View2D } from "../state/model";
import { setTheme, useTheme } from "../state/theme";
import { registerCommand, withKeys } from "../lib/shortcuts";

export function SettingsPopover({ children }: { children: ReactNode }) {
  const settings = useGraph((s) => s.settings);
  const mode = useGraph((s) => s.mode);
  const set = (patch: Partial<GraphSettings>) => useGraph.getState().setSettings(patch);
  const [open, setOpen] = useState(false);
  useEffect(() => registerCommand("settings", () => setOpen((o) => !o)), []);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <Tip label={withKeys("Graph settings", "settings")}><PopoverTrigger asChild>{children}</PopoverTrigger></Tip>
      {/* Escape in a number being typed gives up the number, not the settings. */}
      <PopoverContent align="end" aria-label="Graph settings" data-command="settings" className="w-[19rem]"
        onEscapeKeyDown={(e) => { if (document.activeElement?.matches("[data-draft]")) e.preventDefault(); }}>
        <div className="mb-2.5 flex items-baseline justify-between">
          <span className="text-[1.0625rem]">Graph settings</span>
          <button className="text-[0.8125rem] italic text-muted underline-offset-2 hover:text-text hover:underline aria-disabled:pointer-events-none aria-disabled:opacity-40"
            aria-disabled={isDefaultSettings(settings)} onClick={() => { if (!isDefaultSettings(settings)) resetSettings(); }}>Reset</button>
        </div>
        <ThemeSwitch />
        <div className="mb-2.5" />
        <div className="grid grid-cols-2 gap-x-2.5 gap-y-1.5">
          {mode === "3d" && <>
          <Check checked={!settings.noAxes3d} onChange={(on) => set({ noAxes3d: !on })}>Axes &amp; grid</Check>
          <Check checked={!settings.noAxisNames} onChange={(on) => set({ noAxisNames: !on })}>Axis labels</Check>
          </>}
          <Check checked={settings.grid} onChange={(grid) => set({ grid })}>{mode === "3d" ? "XY plane" : "Grid"}</Check>
          {mode === "2d" && <Check checked={settings.minorGrid} disabled={!settings.grid} onChange={(minorGrid) => set({ minorGrid })}>Minor gridlines</Check>}
          <Check checked={settings.axisNumbers} onChange={(axisNumbers) => set({ axisNumbers, ...(axisNumbers && { xAxisNumbers: true, yAxisNumbers: true }) })}>Axis numbers</Check>
          {mode === "2d" && <>
          <Check checked={settings.arrows} onChange={(arrows) => set({ arrows, ...(arrows && { xAxisArrowMode: undefined, yAxisArrowMode: undefined }) })}>Axis arrows</Check>
          <Check checked={settings.xAxis} onChange={(xAxis) => set({ xAxis })}>Show x-axis</Check>
          <Check checked={settings.yAxis} onChange={(yAxis) => set({ yAxis })}>Show y-axis</Check>
          <Check checked={settings.firstQuadrant} onChange={(firstQuadrant) => set({ firstQuadrant })}>First quadrant</Check>
          </>}
          <Check checked={settings.projector} onChange={(projector) => set({ projector })}>Projector mode</Check>
        </div>
        {mode === "2d" && !settings.xLog && !settings.yLog && <Segmented className="mt-2.5 flex w-full" value={settings.polarGrid ? "polar" : "cartesian"} onChange={(g) => set({ polarGrid: g === "polar" })}
          options={[{ value: "cartesian", label: "Square grid" }, { value: "polar", label: "Polar grid" }]} />}
        {mode === "2d" && <div className="mt-2.5 grid grid-cols-2 gap-x-2.5 gap-y-1.5">
          <Check checked={!!settings.xLog} onChange={(on) => setLogAxis("x", on)}>Log x-axis</Check>
          <Check checked={!!settings.yLog} onChange={(on) => setLogAxis("y", on)}>Log y-axis</Check>
        </div>}
        <div className="mt-2.5 flex items-center justify-between gap-4">
          <span>Grid spacing</span>
          <Range label="Grid spacing" className="w-[140px]" value={settings.gridSpacing} min={GRID_SPACING.min} max={GRID_SPACING.max} step={5}
            onChange={(gridSpacing) => useGraph.getState().commit((st) => ({ settings: { ...st.settings, gridSpacing } }), "gridSpacing")} />
        </div>
        <TickSteps />
        {mode === "2d" && <>
        <Heading>Axis labels</Heading>
        <div className="grid grid-cols-2 gap-2">
          {(["xLabel", "yLabel"] as const).map((k) => (
            <input key={k} value={settings[k]} placeholder={k === "xLabel" ? "x-axis" : "y-axis"} aria-label={k === "xLabel" ? "x-axis label" : "y-axis label"}
              onChange={(e) => useGraph.getState().commit((st) => ({ settings: { ...st.settings, [k]: e.target.value } }), `label:${k}`)}
              className="w-full rounded border border-rule bg-graph px-1.5 py-0.5 italic outline-none placeholder:text-muted focus:border-text" />
          ))}
        </div>
        <Heading>Bounds</Heading>
        <Bounds />
        <div className="mt-2"><Check checked={settings.lockAspect} disabled={!settings.xLog !== !settings.yLog}
          title={!settings.xLog !== !settings.yLog ? "With one log axis, the two axes have no common scale to lock" : undefined} onChange={(lockAspect) => {
          const el = document.querySelector("[data-plot]") as HTMLElement | null;
          const graph = useGraph.getState();
          const view = squareUnits({ ...graph.settings, lockAspect }) && el ? fitAspect(graph.view, el.clientWidth, el.clientHeight) : undefined;
          graph.commit((s) => ({ settings: { ...s.settings, lockAspect }, ...(view && validView(view) ? { view } : {}) }));
        }}>Lock aspect ratio</Check></div>
        </>}
        {mode === "3d" && <>
        <Heading>3D view</Heading>
        <div className="flex items-center justify-between gap-4">
          <span>Perspective</span>
          <Range label="Perspective (left is orthographic)" className="w-[140px]" value={settings.perspective ?? DEFAULT_PERSPECTIVE} min={0} max={1} step={0.05}
            onChange={(perspective) => useGraph.getState().commit((st) => ({ settings: { ...st.settings, perspective } }), "perspective")} />
        </div>
        <div className="mt-2 grid grid-cols-2 gap-x-2.5 gap-y-1.5">
          <Check checked={!!settings.translucent} onChange={(translucent) => set({ translucent })}>Translucent surfaces</Check>
          <Check checked={!!settings.noLighting} onChange={(noLighting) => set({ noLighting })}>Disable lighting</Check>
          <Check checked={!!settings.richLighting} onChange={(richLighting) => set({ richLighting })}>Enhanced lighting</Check>
          <Check checked={!!settings.noRotation} onChange={(noRotation) => set({ noRotation })}>Disable rotation</Check>
          <Check checked={!!settings.noZoom} onChange={(noZoom) => set({ noZoom })}>Disable zoom</Check>
        </div>
        </>}
        <div className="mt-1.5"><Check checked={settings.lockViewport} onChange={(lockViewport) => set({ lockViewport })}>Lock viewport (no pan or zoom)</Check></div>
        <Heading>Angle unit</Heading>
        <Segmented className="flex w-full" value={settings.angleMode} onChange={(angleMode) => set({ angleMode })}
          options={[{ value: "radians", label: "Radians" }, { value: "degrees", label: "Degrees" }]} />
        <Heading>Numbers</Heading>
        <div className="my-1.5 flex items-center justify-between">
          <span>Decimal places</span>
          <span className="inline-flex items-center gap-2.5 rounded-[5px] border border-rule px-2">
            <button className="text-muted hover:text-text" aria-label="Fewer decimal places" onClick={() => set({ decimals: Math.max(0, settings.decimals - 1) })}>−</button>
            {settings.decimals}
            <button className="text-muted hover:text-text" aria-label="More decimal places" onClick={() => set({ decimals: Math.min(12, settings.decimals + 1) })}>+</button>
          </span>
        </div>
        <div className="my-1.5 grid gap-1.5">
          <Check checked={settings.fractions} onChange={(fractions) => set({ fractions })}>Show exact fractions</Check>
          <Check checked={!!settings.decimalComma} onChange={(on) => set({ decimalComma: on || undefined })}
            title="Results use 3,14 and lists use semicolons. Typing a lone 3,14 or a table cell 3,14 reads as 3.14; commas inside brackets and parentheses stay separators.">Decimal comma</Check>
          <Check checked={settings.complex} onChange={(complex) => set({ complex })}>Complex numbers</Check>
        </div>
        <SciExponent value={settings.sciAbove} onCommit={(v) => set({ sciAbove: v })} />
      </PopoverContent>
    </Popover>
  );
}

/** One undoable step: the view switches between values and their logarithms along that axis,
 *  keeping what is in view where it can (graph/axes.ts). A polar grid is not drawn on a log axis, but the choice is kept. */
function setLogAxis(axis: "x" | "y", on: boolean) {
  const el = document.querySelector("[data-plot]") as HTMLElement | null;
  const graph = useGraph.getState();
  const settings: GraphSettings = { ...graph.settings, [axis === "x" ? "xLog" : "yLog"]: on || undefined };
  let view = convertView(graph.view, logAxes(graph.settings), logAxes(settings));
  if (squareUnits(settings) && el) view = fitAspect(view, el.clientWidth, el.clientHeight);
  graph.commit(() => ({ settings, ...(validView(view) ? { view } : {}) }));
}

/** The graph's ticker is document content, not a display setting, so a reset keeps it. */
const resettable = (s: GraphSettings) => {
  const { ticker: _ticker, tickerInterval: _interval, ...rest } = s;
  return rest;
};

function isDefaultSettings(settings: GraphSettings) {
  const current = resettable(settings), defaults = resettable(DEFAULT_SETTINGS);
  return (Object.keys({ ...current, ...defaults }) as (keyof typeof defaults)[]).every((k) => current[k] === defaults[k]);
}

/** One undoable step. The aspect lock comes back on, so square the view the way its checkbox does. */
function resetSettings() {
  const el = document.querySelector("[data-plot]") as HTMLElement | null;
  const graph = useGraph.getState();
  // Log axes go back to linear, so the view does too.
  const hadLog = !!(graph.settings.xLog || graph.settings.yLog);
  const linear = hadLog ? convertView(graph.view, logAxes(graph.settings), { x: false, y: false }) : graph.view;
  const view = DEFAULT_SETTINGS.lockAspect && !squareUnits(graph.settings) && el
    ? fitAspect(linear, el.clientWidth, el.clientHeight) : hadLog ? linear : undefined;
  graph.commit((s) => ({
    settings: { ...DEFAULT_SETTINGS, ticker: s.settings.ticker, tickerInterval: s.settings.tickerInterval },
    ...(view && validView(view) ? { view } : {}),
  }));
}

function ThemeSwitch() {
  const theme = useTheme();
  return (
    <Segmented className="flex w-full" value={theme} onChange={setTheme}
      options={[{ value: "system", label: "System" }, { value: "light", label: "Light" }, { value: "dark", label: "Dark" }]} />
  );
}

const Heading = ({ children }: { children: ReactNode }) => (
  <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[0.8125rem] italic text-muted">{children}</div>
);

/** Subscribes to the view, for the zoom that decides whether a step can be drawn. */
function TickSteps() {
  const settings = useGraph((s) => s.settings);
  const mode = useGraph((s) => s.mode);
  const tooSmall = useGraph((s) => s.mode === "2d" && (["x", "y"] as const).filter((axis) => {
    const step = parseTickStep(axis === "x" ? s.settings.xTickStep : s.settings.yTickStep);
    if (!step || (axis === "x" ? s.settings.xLog : s.settings.yLog)) return false;
    const span = axis === "x" ? s.view.xMax - s.view.xMin : s.view.yMax - s.view.yMin;
    const pixels = axis === "x" ? s.graphSize.width : s.graphSize.height;
    return pixels > 0 && !tickStepFits(step.step, span / pixels);
  }).join(" and "));
  return (
    <>
      <div className="mt-2.5 flex items-center justify-between gap-3">
        <span>Tick step</span>
        <span className="grid grid-cols-2 gap-2">
          {(["xTickStep", "yTickStep"] as const).filter((k) => mode === "2d" || k === "xTickStep").map((k) => (
            <input key={k} value={settings[k]} placeholder={k === "xTickStep" ? "x: auto" : "y: auto"} aria-label={k === "xTickStep" ? "x-axis tick step" : "y-axis tick step"} spellCheck={false}
              aria-invalid={!!settings[k]?.trim() && !parseTickStep(settings[k])}
              onChange={(e) => useGraph.getState().commit((st) => ({ settings: { ...st.settings, [k]: e.target.value } }), `tick:${k}`)}
              className="w-[4.5rem] rounded border border-rule bg-graph px-1.5 py-0.5 outline-none placeholder:text-muted focus:border-text aria-invalid:border-accent" />
          ))}
        </span>
      </div>
      {tooSmall && <div role="status" className="mt-1 text-[0.75rem] italic text-accent">The {tooSmall} step is too small to draw at this zoom, so it is automatic for now.</div>}
      <div className="mt-1 text-[0.75rem] italic text-muted">A number, or pi/2. Blank is automatic. 3D uses the x step.</div>
    </>
  );
}

type Edge = "xMin" | "xMax" | "yMin" | "yMax";

/** Why a typed bound cannot be used, or null. */
export function boundProblem(edge: Edge, value: number | null, view: View2D, log: boolean): string | null {
  if (value === null || !Number.isFinite(value)) return `${edge} needs to be a number.`;
  if (log && value <= 0) return `${edge} is on a log axis, so it must be above 0.`;
  const next = { ...view, [edge]: viewValue(log, value) }, axis = edge[0] as "x" | "y";
  if (next[`${axis}Min`] >= next[`${axis}Max`]) return `${axis}Min must be less than ${axis}Max.`;
  return validView(next) ? null : "That window is too large or too small to draw.";
}

/** Subscribes to the view itself: it is mounted only while the settings popover is open. */
function Bounds() {
  const view = useGraph((s) => s.view);
  const settings = useGraph((s) => s.settings);
  const [problem, setProblem] = useState<{ edge: Edge; text: string } | null>(null);
  // On a log axis the view holds logarithms; the fields show and take the values themselves.
  const log = (edge: Edge) => edge.startsWith("x") ? !!settings.xLog : !!settings.yLog;
  const field = (edge: Edge) => (
    <NumberField key={edge} value={realValue(log(edge), view[edge])} label={edge} invalid={problem?.edge === edge} onEdit={() => setProblem(null)}
      onCommit={(v) => {
        // One typed span is one edit: reject a bad window before it reaches the history.
        const text = boundProblem(edge, v, useGraph.getState().view, log(edge));
        setProblem(text ? { edge, text } : null);
        if (!text) useGraph.getState().commit((s) => ({ settings: { ...s.settings, lockAspect: false }, view: { ...s.view!, [edge]: viewValue(log(edge), v!) } }));
      }} />
  );
  return (
    <>
      <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-x-2 gap-y-1.5">
        {field("xMin")}<span className="text-center italic text-muted">≤ x ≤</span>{field("xMax")}
        {field("yMin")}<span className="text-center italic text-muted">≤ y ≤</span>{field("yMax")}
      </div>
      {problem && <div role="alert" className="mt-1 text-[0.75rem] italic text-accent">{problem.text}</div>}
    </>
  );
}

/** Rounded at rest and exact while focused. A draft is committed on Enter or on leaving, and Escape drops it.
 *  `onCommit` gets null for something that is not a number. */
function NumberField({ value, onCommit, onEdit, label, invalid }: { value: number; onCommit: (v: number | null) => void; onEdit: () => void; label: string; invalid: boolean }) {
  const [draft, setDraft] = useState<string | null>(null);
  const [focused, setFocused] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const revision = useRef(0);
  const exact = String(value).replace("-", "−");
  const shown = focused ? exact : Number(value.toPrecision(4)).toString().replace("-", "−");
  // Swapping the text drops the selection made by tabbing in; typing should still replace the number.
  const resting = draft === null;
  useLayoutEffect(() => { if (focused && resting) input.current?.select(); }, [focused, resting, exact]);
  const commit = async () => {
    const text = draft?.trim();
    setDraft(null);
    if (!text || text === exact) return;
    const id = ++revision.current;
    const n = await evaluateNumericInput(text, useGraph.getState().settings);
    if (revision.current === id) onCommit(n);
  };
  return (
    <input ref={input} aria-label={label} aria-invalid={invalid} value={draft ?? shown} data-draft={draft === null ? undefined : ""}
      onFocus={() => setFocused(true)}
      onChange={(e) => { revision.current++; setDraft(e.target.value); onEdit(); }}
      onBlur={() => { setFocused(false); void commit(); }}
      onKeyDown={(e) => { if (e.key === "Escape") setDraft(null); if (e.key === "Enter") void commit(); }}
      className="w-full rounded border border-rule bg-graph px-1.5 py-0.5 text-right outline-none focus:border-text aria-invalid:border-accent" />
  );
}

/** The exponent of scientific notation: a draft is committed on Enter or blur, never while typing. */
function SciExponent({ value, onCommit }: { value: number; onCommit: (v: number) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState(false);
  const commit = () => {
    if (draft === null) return;
    const n = Number(draft), good = Number.isInteger(n) && n >= 2 && n <= 15;
    setDraft(null);
    setError(!good);
    if (good) onCommit(n);
  };
  return (
    <>
      <div className="my-1.5 flex items-center justify-between">
        <span>Scientific notation above</span>
        <span className="inline-flex items-center gap-1 text-muted">
          <span>10</span>
          <input type="number" min={2} max={15} value={draft ?? value} aria-label="Scientific notation exponent" aria-invalid={error} data-draft={draft === null ? undefined : ""}
            onChange={(e) => { setDraft(e.target.value); setError(false); }}
            onBlur={commit}
            onKeyDown={(e) => { if (e.key === "Escape") { setDraft(null); setError(false); } if (e.key === "Enter") commit(); }}
            className="w-9 -translate-y-1 rounded border border-rule bg-graph px-1 text-[0.75rem] text-text aria-invalid:border-accent" />
        </span>
      </div>
      {error && <div role="alert" className="text-[0.75rem] italic text-accent">Enter a whole number from 2 through 15.</div>}
    </>
  );
}
