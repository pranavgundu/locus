import { useEffect, useRef, useState, type ReactNode } from "react";
import { useGraph } from "../state/store";
import { exportPNG, exportSVG } from "../graph/exporter";
import { readDesmos } from "../io/desmos";
import { GRAPH_FILE_EXTENSION, openGraphFile, saveGraphFile } from "../io/graph-file";
import { fitAspect } from "../graph/Plot2D";
import {
  Check, Dialog, DialogClose, DialogContent, Icon, IconButton, Menu, MenuContent, MenuItem, MenuSeparator,
  MenuTrigger, Popover, PopoverContent, PopoverTrigger, Range, Segmented, Tip,
} from "./ui";
import { evaluateNumericInput } from "../engine/numeric-input";
import { parseTickStep } from "../graph/ticks";
import { convertView, logAxes, realValue, squareUnits, viewValue } from "../graph/log-axes";
import { GUIDE } from "../lib/guide";
import { copyLatex as writeLatexToClipboard } from "../io/clipboard";
import { shareGraph } from "../io/share";
import { EmbedDialog } from "./EmbedDialog";
import { subscribeNotice } from "../lib/notice";
import { DEFAULT_PERSPECTIVE, DEFAULT_SETTINGS, GRID_SPACING, validView, type GraphSettings, type View2D } from "../state/model";
import { setTheme, useTheme } from "../state/theme";
import { useMobileLayout } from "./mobile";
import { isTauri } from "@tauri-apps/api/core";
import { ariaKeys, keysFor, registerCommand, runCommand, withKeys } from "../lib/shortcuts";

export function Toolbar() {
  const mobile = useMobileLayout();
  const title = useGraph((s) => s.title);
  const mode = useGraph((s) => s.mode);
  const canUndo = useGraph((s) => s.past.length > 0);
  const canRedo = useGraph((s) => s.future.length > 0);
  const [importing, setImporting] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [embedding, setEmbedding] = useState(false);
  const [copyStatus, setCopyStatus] = useState<"copied" | "error" | null>(null);
  const [exportStatus, setExportStatus] = useState<string | null>(null);

  // One timer per status, so an older timeout never clears a newer message early.
  const copyTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const statusTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => { clearTimeout(copyTimer.current); clearTimeout(statusTimer.current); }, []);
  const flash = (message: string | null, ms = 4000) => {
    clearTimeout(statusTimer.current);
    setExportStatus(message || null);
    if (message) statusTimer.current = setTimeout(() => setExportStatus(null), ms);
  };
  const copyLatex = async () => {
    const copied = await writeLatexToClipboard(useGraph.getState().rows);
    setCopyStatus(copied ? "copied" : "error");
    clearTimeout(copyTimer.current);
    copyTimer.current = setTimeout(() => setCopyStatus(null), 2500);
  };
  const fileInput = useRef<HTMLInputElement>(null);
  const openFile = async (file: File | undefined) => {
    if (!file) return;
    const error = await openGraphFile(file);
    if (error) flash(error);
  };
  const exportImage = async (format: "png" | "svg") => {
    const result = await (format === "png" ? exportPNG() : exportSVG());
    flash(result);
  };
  const notify = (message: string) => flash(message);
  const share = async () => notify(await shareGraph(mobile));
  const exportRef = useRef(exportImage);
  exportRef.current = exportImage;
  // Messages from elsewhere in the app (a share link that could not be opened).
  useEffect(() => subscribeNotice(notify), []);
  useEffect(() => {
    const off = [
      registerCommand("open", () => fileInput.current?.click()),
      registerCommand("export", () => { void exportRef.current("png"); }),
      registerCommand("clear", () => setClearing(true)),
      registerCommand("guide", () => { void openGuideWindow(); }),
    ];
    return () => off.forEach((f) => f());
  }, []);

  return (
    <header className="graph-toolbar col-span-full flex min-h-[46px] flex-wrap items-center gap-1 border-b border-rule bg-chrome px-2 min-[680px]:pl-4">
      <span className="graph-brand text-[17px]">Locus</span>
      <input value={title} aria-label="Graph title" onChange={(e) => useGraph.getState().setTitle(e.target.value)}
        className="graph-title mr-auto min-w-0 flex-1 max-w-[260px] truncate rounded bg-transparent px-1 py-0.5 text-[14px] italic text-muted outline-none hover:bg-hover focus:bg-paper focus:text-text" />
      {copyStatus && <span role={copyStatus === "error" ? "alert" : "status"} className="copy-status mr-2 text-[13px] italic text-muted">{copyStatus === "copied" ? "LaTeX copied" : "Could not copy LaTeX"}</span>}
      {exportStatus && <span role="alert" className="mr-2 text-[13px] italic text-muted">{exportStatus}</span>}
      <Segmented className="graph-mode" value={mode} onChange={(m) => useGraph.getState().setMode(m)} options={[{ value: "2d", label: "2D" }, { value: "3d", label: "3D" }]} />
      {!mobile && <>
        <Sep />
        <Tip label={withKeys("Undo", "undo")}><IconButton label="Undo" disabled={!canUndo} onClick={() => useGraph.getState().undo()}><Icon name="undo" /></IconButton></Tip>
        <Tip label={withKeys("Redo", "redo")}><IconButton label="Redo" disabled={!canRedo} onClick={() => useGraph.getState().redo()}><Icon name="redo" /></IconButton></Tip>
        <Sep />
      </>}
      <SettingsPopover>
        <IconButton label="Graph settings"><Icon name="settings" /></IconButton>
      </SettingsPopover>
      <Menu>
        <Tip label="File"><MenuTrigger asChild><IconButton label="File"><Icon name="folder" /></IconButton></MenuTrigger></Tip>
        <MenuContent align="end">
          <MenuItem onSelect={saveGraphFile} hint={keysFor("save")} aria-keyshortcuts={ariaKeys("save")}>Save graph…</MenuItem>
          <MenuItem onSelect={() => fileInput.current?.click()} hint={keysFor("open")} aria-keyshortcuts={ariaKeys("open")}>Open graph…</MenuItem>
          <MenuItem onSelect={() => setImporting(true)}>Import from Desmos…</MenuItem>
          <MenuItem onSelect={() => runCommand("history")}>Version history…</MenuItem>
          <MenuSeparator />
          <MenuItem onSelect={() => setClearing(true)} hint={keysFor("clear")} aria-keyshortcuts={ariaKeys("clear")}>New graph…</MenuItem>
          {mobile && <><MenuSeparator /><MenuItem onSelect={openGuideWindow}>Guide</MenuItem></>}
        </MenuContent>
      </Menu>
      <Menu>
        <Tip label="Export"><MenuTrigger asChild><IconButton label="Export"><Icon name="export" /></IconButton></MenuTrigger></Tip>
        <MenuContent align="end">
          <MenuItem onSelect={() => { void exportImage("png"); }} hint={keysFor("export")} aria-keyshortcuts={ariaKeys("export")}>Export image</MenuItem>
          <MenuItem onSelect={() => { void exportImage("svg"); }} disabled={mode === "3d"} className="data-[disabled]:opacity-40">Export SVG</MenuItem>
          <MenuItem onSelect={() => { void share(); }}>Copy share link</MenuItem>
          <MenuItem onSelect={() => setEmbedding(true)}>Embed on a website…</MenuItem>
          <MenuItem onSelect={copyLatex}>Copy LaTeX</MenuItem>
        </MenuContent>
      </Menu>
      {!mobile && <Menu>
        <Tip label="Help"><MenuTrigger asChild><IconButton label="Help"><Icon name="help" /></IconButton></MenuTrigger></Tip>
        <MenuContent align="end">
          <MenuItem onSelect={openGuideWindow} hint={keysFor("guide")} aria-keyshortcuts={ariaKeys("guide")}>Guide</MenuItem>
          <MenuItem onSelect={() => runCommand("help")} hint={keysFor("help")} aria-keyshortcuts={ariaKeys("help")}>Keyboard shortcuts</MenuItem>
        </MenuContent>
      </Menu>}
      <input ref={fileInput} type="file" accept={`${GRAPH_FILE_EXTENSION},application/json`} className="hidden" aria-label="Open graph file"
        onChange={(e) => { void openFile(e.target.files?.[0]); e.target.value = ""; }} />
      <ImportDialog open={importing} onOpenChange={setImporting} />
      <ClearDialog open={clearing} onOpenChange={setClearing} />
      <EmbedDialog open={embedding} onOpenChange={setEmbedding} />
    </header>
  );
}

/** Browsers open the guide in a new tab; the desktop app gives it a window of its own. */
async function openGuideWindow() {
  if (!isTauri()) {
    window.open(GUIDE, "_blank", "noopener");
    return;
  }
  const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
  const open = await WebviewWindow.getByLabel("guide");
  if (open) return open.setFocus();
  new WebviewWindow("guide", { url: GUIDE, title: "Locus Guide", width: 1000, height: 760 });
}

const Sep = () => <div className="hidden min-[440px]:block mx-2 h-5 w-px bg-rule" />;

function SettingsPopover({ children }: { children: ReactNode }) {
  const settings = useGraph((s) => s.settings);
  const mode = useGraph((s) => s.mode);
  const set = (patch: Partial<GraphSettings>) => useGraph.getState().setSettings(patch);
  const [open, setOpen] = useState(false);
  useEffect(() => registerCommand("settings", () => setOpen((o) => !o)), []);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <Tip label={withKeys("Graph settings", "settings")}><PopoverTrigger asChild>{children}</PopoverTrigger></Tip>
      <PopoverContent align="end" className="w-[304px]">
        <div className="mb-2.5 flex items-baseline justify-between">
          <span className="text-[17px]">Graph settings</span>
          <button className="text-[13px] italic text-muted underline-offset-2 hover:text-text hover:underline disabled:pointer-events-none disabled:opacity-40"
            disabled={isDefaultSettings(settings)} onClick={resetSettings}>Reset</button>
        </div>
        <ThemeSwitch />
        <div className="mb-2.5" />
        <div className="grid grid-cols-2 gap-x-2.5 gap-y-1.5">
          {mode === "3d" && <>
          <Check checked={!settings.noAxes3d} onChange={(on) => set({ noAxes3d: !on })}>Axes &amp; grid</Check>
          <Check checked={!settings.noAxisNames} onChange={(on) => set({ noAxisNames: !on })}>Axis labels</Check>
          </>}
          <Check checked={settings.grid} onChange={(grid) => set({ grid })}>{mode === "3d" ? "XY plane" : "Grid"}</Check>
          {mode === "2d" && <Check checked={settings.minorGrid} onChange={(minorGrid) => set({ minorGrid })}>Minor gridlines</Check>}
          <Check checked={settings.axisNumbers} onChange={(axisNumbers) => set({ axisNumbers, ...(axisNumbers && { xAxisNumbers: true, yAxisNumbers: true }) })}>Axis numbers</Check>
          {mode === "2d" && <>
          <Check checked={settings.arrows} onChange={(arrows) => set({ arrows, ...(arrows && { xAxisArrowMode: undefined, yAxisArrowMode: undefined }) })}>Axis arrows</Check>
          <Check checked={settings.xAxis} onChange={(xAxis) => set({ xAxis })}>Show x-axis</Check>
          <Check checked={settings.yAxis} onChange={(yAxis) => set({ yAxis })}>Show y-axis</Check>
          <Check checked={settings.firstQuadrant} onChange={(firstQuadrant) => set({ firstQuadrant })}>First quadrant</Check>
          <Check checked={settings.projector} onChange={(projector) => set({ projector })}>Projector mode</Check>
          </>}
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
        <div className="mt-2.5 flex items-center justify-between gap-3">
          <span>Tick step</span>
          <span className="grid grid-cols-2 gap-2">
            {(["xTickStep", "yTickStep"] as const).filter(k => mode === "2d" || k === "xTickStep").map((k) => (
              <input key={k} value={settings[k]} placeholder={k === "xTickStep" ? "x: auto" : "y: auto"} aria-label={k === "xTickStep" ? "x-axis tick step" : "y-axis tick step"} spellCheck={false}
                aria-invalid={!!settings[k]?.trim() && !parseTickStep(settings[k])}
                onChange={(e) => useGraph.getState().commit((st) => ({ settings: { ...st.settings, [k]: e.target.value } }), `tick:${k}`)}
                className="w-[72px] rounded border border-rule bg-graph px-1.5 py-0.5 outline-none placeholder:text-muted/60 focus:border-text aria-invalid:border-accent" />
            ))}
          </span>
        </div>
        <div className="mt-1 text-[12px] italic text-muted">A number, or pi/2. Blank is automatic. 3D uses the x step.</div>
        {mode === "2d" && <>
        <Heading>Axis labels</Heading>
        <div className="grid grid-cols-2 gap-2">
          {(["xLabel", "yLabel"] as const).map((k) => (
            <input key={k} value={settings[k]} placeholder={k === "xLabel" ? "x-axis" : "y-axis"} aria-label={k === "xLabel" ? "x-axis label" : "y-axis label"}
              onChange={(e) => useGraph.getState().commit((st) => ({ settings: { ...st.settings, [k]: e.target.value } }), `label:${k}`)}
              className="w-full rounded border border-rule bg-graph px-1.5 py-0.5 italic outline-none placeholder:text-muted/60 focus:border-text" />
          ))}
        </div>
        <Heading>Bounds</Heading>
        <Bounds />
        <div className="mt-2"><Check checked={settings.lockAspect} onChange={(lockAspect) => {
          const el = document.querySelector("[data-plot]") as HTMLElement | null;
          const graph = useGraph.getState();
          const view = lockAspect && el ? fitAspect(graph.view, el.clientWidth, el.clientHeight) : undefined;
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
        <div className="my-1.5 flex items-center justify-between">
          <span>Show exact fractions</span>
          <input type="checkbox" checked={settings.fractions} onChange={(e) => set({ fractions: e.target.checked })} className="h-3.5 w-3.5 accent-[var(--text)]" aria-label="Show exact fractions" />
        </div>
        <div className="my-1.5 flex items-center justify-between">
          <span>Complex numbers</span>
          <input type="checkbox" checked={settings.complex} onChange={(e) => set({ complex: e.target.checked })} className="h-3.5 w-3.5 accent-[var(--text)]" aria-label="Complex numbers" />
        </div>
        <div className="my-1.5 flex items-center justify-between">
          <span>Scientific notation above</span>
          <SciExponent value={settings.sciAbove} onCommit={(v) => set({ sciAbove: v })} />
        </div>
      </PopoverContent>
    </Popover>
  );
}

/** One undoable step: the view switches between values and their logarithms along that axis,
 *  keeping what is in view where it can (graph/log-axes.ts). */
function setLogAxis(axis: "x" | "y", on: boolean) {
  const el = document.querySelector("[data-plot]") as HTMLElement | null;
  const graph = useGraph.getState();
  const settings: GraphSettings = { ...graph.settings, [axis === "x" ? "xLog" : "yLog"]: on || undefined, ...(on && { polarGrid: false }) };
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
  <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[13px] italic text-muted">{children}</div>
);

/** Subscribes to the view itself: it is mounted only while the settings popover is open. */
function Bounds() {
  const view = useGraph((s) => s.view);
  const settings = useGraph((s) => s.settings);
  // On a log axis the view holds logarithms; the fields show and take the values themselves.
  const log = (key: keyof View2D) => key.startsWith("x") ? !!settings.xLog : !!settings.yLog;
  const field = (key: keyof View2D) => (
    <NumberField key={key} value={realValue(log(key), view[key])} label={key}
      // One typed span is one edit: reject a bad window before it reaches the history.
      validate={(v) => validView({ ...useGraph.getState().view, [key]: viewValue(log(key), v) })}
      onCommit={(v) => useGraph.getState().commit((s) => ({ settings: { ...s.settings, lockAspect: false }, view: { ...s.view!, [key]: viewValue(log(key), v) } }))} />
  );
  return (
    <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-x-2 gap-y-1.5">
      {field("xMin")}<span className="text-center italic text-muted">≤ x ≤</span>{field("xMax")}
      {field("yMin")}<span className="text-center italic text-muted">≤ y ≤</span>{field("yMax")}
    </div>
  );
}

function NumberField({ value, onCommit, label, validate }: { value: number; onCommit: (v: number) => void; label: string; validate?: (v: number) => boolean }) {
  const shown = Number(value.toPrecision(4)).toString().replace("-", "−");
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const cancelled = useRef(false);
  const exact = String(value).replace("-", "−");
  const revision = useRef(0);
  const commit = async () => {
    setText(null);
    if (cancelled.current || !text?.trim() || text === exact) return;
    const id = ++revision.current;
    const n = await evaluateNumericInput(text, useGraph.getState().settings);
    if (revision.current !== id) return;
    if (n === null) { setError("Not a number"); return; }
    if (validate && !validate(n)) { setError("The window needs two finite numbers with a positive span."); return; }
    setError(null); onCommit(n);
  };
  return (
    <span className="block">
      <input aria-label={label} value={text ?? shown} onFocus={() => { revision.current++; cancelled.current = false; setText(exact); setError(null); }} onChange={(e) => { setText(e.target.value); setError(null); }}
        onBlur={() => commit()}
        onKeyDown={(e) => { if (e.key === "Escape") { cancelled.current = true; e.currentTarget.blur(); } if (e.key === "Enter") e.currentTarget.blur(); }}
        className="w-full rounded border border-rule bg-graph px-1.5 py-0.5 text-right outline-none focus:border-text" />
      {error && <span role="alert" className="mt-0.5 block text-[11px] italic text-accent">{error}</span>}
    </span>
  );
}

/** The exponent of scientific notation: a draft is committed on Enter or blur, never while typing. */
function SciExponent({ value, onCommit }: { value: number; onCommit: (v: number) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const skipBlur = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const shown = String(value);
  const commit = () => {
    if (draft === null || skipBlur.current) return;
    const n = Number(draft);
    if (Number.isInteger(n) && n >= 2 && n <= 15) { onCommit(n); setDraft(null); setError(null); }
    else { setDraft(null); setError("Enter a whole number from 2 through 15."); }
  };
  return (
    <span className="inline-flex items-center gap-1 text-muted">
      <span>10</span>
      <input type="number" min={2} max={15} value={draft ?? shown} aria-label="Scientific notation exponent" placeholder={shown}
        onFocus={() => { skipBlur.current = false; setDraft(String(value)); setError(null); }}
        onChange={(e) => { setDraft(e.target.value); setError(null); }}
        onBlur={() => commit()}
        onKeyDown={(e) => {
          if (e.key === "Escape") { e.stopPropagation(); skipBlur.current = true; setDraft(null); setError(null); (e.currentTarget as HTMLInputElement).blur(); }
          if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
        }}
        className="w-9 -translate-y-1 rounded border border-rule bg-graph px-1 text-[12px] text-text" />
      {error && <span role="alert" className="text-[12px] italic text-accent">{error}</span>}
    </span>
  );
}

function ClearDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="New graph" description="This removes every expression and resets the title, settings, view, and mode. Undo brings it all back.">
        <div className="mt-3 flex justify-end gap-2">
          <DialogClose className="rounded border border-rule px-3 py-1 hover:bg-hover">Cancel</DialogClose>
          <button onClick={() => { useGraph.getState().clearAll(); onOpenChange(false); }} className="rounded bg-text px-3 py-1 text-paper">New graph</button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function ImportDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const attemptId = useRef(0);
  const controller = useRef<AbortController | null>(null);
  const run = async () => {
    // Every attempt owns an abort controller and an id; a cancel or a newer import retires the older one.
    controller.current?.abort();
    const c = new AbortController();
    const id = attemptId.current + 1;
    attemptId.current = id;
    controller.current = c;
    setBusy(true);
    setError(null);
    try {
      const doc = await readDesmos(text, c.signal);
      if (attemptId.current !== id) return; // canceled, or superseded by a newer import
      useGraph.getState().load(doc);
      onOpenChange(false);
      setText("");
    } catch (e) {
      if (attemptId.current !== id) return;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (attemptId.current === id) setBusy(false);
    }
  };
  const cancel = () => {
    attemptId.current++;
    controller.current?.abort();
    controller.current = null;
    setBusy(false);
    setError(null);
    onOpenChange(false);
  };
  return (
    <Dialog open={open} onOpenChange={(o) => { if (o) onOpenChange(o); else cancel(); }}>
      <DialogContent title="Import from Desmos" description="Paste a link to a Desmos graph (graphing calculator, 3D or Geometry), or the JSON from Calc.getState(). This replaces the current graph; Undo brings it back.">
        <textarea autoFocus value={text} onChange={(e) => setText(e.target.value)} rows={6} placeholder={"https://www.desmos.com/calculator/…\nhttps://www.desmos.com/3d/…\nhttps://www.desmos.com/geometry/…"}
          className="w-full resize-y rounded border border-rule bg-graph p-2 font-mono text-[13px] outline-none focus:border-text" />
        {error && <p className="mt-2 text-[14px] italic text-accent">{error}</p>}
        <div className="mt-3 flex justify-end gap-2">
          <DialogClose className="rounded border border-rule px-3 py-1 hover:bg-hover">Cancel</DialogClose>
          <button disabled={!text.trim() || busy} onClick={run} className="rounded bg-text px-3 py-1 text-paper disabled:opacity-40">{busy ? "Importing…" : "Import"}</button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
