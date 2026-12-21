import { retry } from "./io/autosave";
import { useEffect, useRef, useState } from "react";
import { ExpressionTray, type TraySize } from "./components/expressions/Tray";
import { revealExpressionEditor, useMobileLayout } from "./components/mobile";
import { Toolbar } from "./components/Toolbar";
import { ExpressionList } from "./components/expressions/List";
import { Keypad } from "./components/Keypad";
import { Icon, TooltipProvider } from "./components/ui";
import { Plot2D } from "./graph/Plane";
import { LazyPlot3D } from "./graph/Lazy";
import { useGraph } from "./state/store";
import { SliderPlayback } from "./state/playback";
import { startSceneSync, useScene } from "./engine/scene";
import { engine } from "./engine/backend";
import { runSource } from "./engine/actions";
import { match } from "./lib/shortcuts";
import { runShortcut } from "./lib/commands";
import { SlowNotice } from "./components/Slow";
import { PaletteDialog } from "./components/dialogs/Palette";
import { ShortcutsDialog } from "./components/dialogs/Shortcuts";
import { VersionHistoryDialog } from "./components/dialogs/History";
import { Embed } from "./components/Embed";
import { EMBED } from "./lib/embed";
import { Boundary, crashScreen } from "./components/Boundary";
import { RestoreOffer } from "./components/Restore";
import { UpdateOffer } from "./components/Update";
import { setPresenting, usePresenting } from "./state/present";
import { keysFor } from "./lib/shortcuts";

const LIST_KEY = "locus:list-width";
const readWidth = () => {
  try {
    const width = Number(localStorage.getItem(LIST_KEY));
    if (width > 0 && Number.isFinite(width)) return width;
  } catch { /* storage can be unavailable */ }
  return 380;
};

/** The calculator, or just the graph when the page is embedded in another site. */
export function App() {
  return <Boundary fallback={crashScreen}>{EMBED ? <Embed options={EMBED} /> : <Calculator />}</Boundary>;
}

function Calculator() {
  const mode = useGraph((s) => s.mode);
  const keypad = useGraph((s) => s.keypad);
  const failure = useScene((s) => s.failure);
  const saveState = useGraph((s) => s.saveState);
  const [listWidth, setListWidth] = useState(readWidth);
  const [tray, setTray] = useState<TraySize>("split");
  const mobile = useMobileLayout();
  const presenting = usePresenting();
  const traySize = mobile && keypad && tray === "collapsed" ? "split" : tray;

  // iOS and some embedded browsers resize only the visual viewport for text input.
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!mobile || !viewport) return;
    const resize = () => {
      if (viewport.scale !== 1) return;
      document.documentElement.style.setProperty("--visible-height", `${viewport.height}px`);
      const active = document.activeElement;
      if (active instanceof HTMLElement && active.matches("input, textarea") && !active.closest("[data-math-editor]")) {
        revealExpressionEditor(active);
      }
    };
    resize();
    viewport.addEventListener("resize", resize);
    return () => {
      viewport.removeEventListener("resize", resize);
      document.documentElement.style.removeProperty("--visible-height");
    };
  }, [mobile]);

  const changeTray = (size: TraySize) => {
    if (size === "collapsed") {
      const active = document.activeElement;
      if (active instanceof HTMLElement && active.closest("#expression-panel")) active.blur();
      useGraph.setState({ keypad: false });
    }
    setTray(size);
  };

  useEffect(() => startSceneSync(), []);
  useShortcuts(setTray);
  useSliderPlayback();
  useTicker();

  const resize = useRef<{ x: number; w: number } | null>(null);
  const onDividerDown = (e: React.PointerEvent) => {
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    resize.current = { x: e.clientX, w: e.currentTarget.parentElement!.getBoundingClientRect().width };
  };
  const listMin = 280;
  const maxListWidth = () => Math.max(listMin, Math.floor(window.innerWidth * 0.6));
  const clampListWidth = (width: number) => Math.max(listMin, Math.min(maxListWidth(), width));
  const saveListWidth = (width: number) => {
    try { localStorage.setItem(LIST_KEY, String(width)); } catch { /* per-viewer convenience only */ }
  };
  const onDividerMove = (e: React.PointerEvent) => {
    if (!resize.current) return;
    setListWidth(clampListWidth(resize.current.w + e.clientX - resize.current.x));
  };
  const onDividerUp = () => {
    resize.current = null;
    saveListWidth(listWidth);
  };

  return (
    <TooltipProvider>
      <RestoreOffer />
      <UpdateOffer />
      {presenting && <button data-present-exit onClick={() => setPresenting(false)} title={`Esc or ${keysFor("present")}`}
        className="fixed right-3 top-3 z-40 rounded border border-rule bg-chrome px-2.5 py-1 text-[13px] text-muted opacity-30 shadow hover:opacity-100 focus-visible:opacity-100">Exit presentation</button>}
      <div className="locus-layout grid h-full" data-mobile={mobile || undefined} data-present={presenting || undefined} data-keypad={keypad} data-tray={traySize}
        style={{ "--list-width": `${listWidth}px` } as React.CSSProperties}
        onFocusCapture={(event) => {
          const target = event.target;
          if (!mobile || !(target instanceof HTMLElement) || target.closest("[data-math-editor]")) return;
          if (target.matches("input:not([type=checkbox]):not([type=color]):not([type=file]), textarea")) {
            useGraph.setState({ keypad: false });
            requestAnimationFrame(() => {
              if (document.activeElement === target) revealExpressionEditor(target);
            });
          }
        }}>
        <Toolbar />
        <aside aria-label="Expressions" className="expression-sidebar relative flex min-h-0 min-w-0 flex-col border-r border-rule bg-paper">
          {mobile && <ExpressionTray size={traySize} onSizeChange={changeTray} />}
          <div id="expression-panel" className="flex min-h-0 flex-1 flex-col">
            <ExpressionList />
            {!keypad && !mobile && (
              <button aria-label="Show keypad" title="Keypad" onClick={() => useGraph.getState().toggleKeypad()}
                className="absolute bottom-3 left-3 z-10 grid h-9 w-12 place-items-center rounded-lg border border-rule bg-chrome text-muted shadow-[0_1px_4px_rgb(0_0_0/0.08)] hover:bg-hover hover:text-text">
                <Icon name="keypad" className="h-5 w-5" />
              </button>
            )}
          </div>
          {failure && <div className="border-t border-rule bg-chrome px-4 py-2 text-[13px] italic text-accent">The calculation engine stopped: {failure}</div>}
          {saveState.status !== "idle" && <div role="alert" className="border-t border-rule bg-chrome px-4 py-2 text-[13px] italic text-accent">Autosave could not save this graph: {saveState.message ?? "storage full"}. <button className="ml-2 underline" onClick={retry}>Retry save</button></div>}
          {!mobile && <div role="separator" aria-orientation="vertical" aria-label="Resize expression list" aria-controls="expression-panel"
            tabIndex={0} aria-valuemin={listMin} aria-valuemax={maxListWidth()} aria-valuenow={Math.round(clampListWidth(listWidth))}
            onKeyDown={e => {
              const next = e.key === "Home" ? listMin : e.key === "End" ? maxListWidth()
                : e.key === "ArrowLeft" ? listWidth - 16 : e.key === "ArrowRight" ? listWidth + 16 : null;
              if (next === null) return;
              e.preventDefault();
              const width = clampListWidth(next);
              setListWidth(width);
              saveListWidth(width);
            }}
            className="absolute -right-[3px] top-0 z-10 h-full w-[6px] cursor-col-resize hover:bg-rule/60 focus-visible:bg-accent"
            onPointerDown={onDividerDown} onPointerMove={onDividerMove} onPointerUp={onDividerUp} onPointerCancel={() => { resize.current = null; }} />}
        </aside>
        <main data-plot className="relative min-h-0 min-w-0">{mode === "2d" ? <Plot2D /> : <LazyPlot3D />}<SlowNotice /></main>
        {keypad && <Keypad mobile={mobile} />}
      </div>
      <ShortcutsDialog />
      <PaletteDialog />
      <VersionHistoryDialog />
    </TooltipProvider>
  );
}

/** App-wide shortcuts (src/lib/shortcuts.ts). They are caught before any editor sees the key, so
 *  undo and redo, for one, run the app's single history rather than the editor's own. */
function useShortcuts(setTray: React.Dispatch<React.SetStateAction<TraySize>>) {
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return;
      const shortcut = match(e);
      if (!shortcut) return;
      const target = e.target instanceof Element ? e.target : null;
      // Dialogs and menus keep their own keys; only undo, redo and the help come through.
      const overlay = target?.closest("[role=dialog], [role=menu], [role=listbox]");
      if (overlay && !["undo", "redo", "help", "palette"].includes(shortcut.id)) return;
      // Undo and redo run the app's history only from the math editors and the list's own fields. A dialog's
      // field or a plain input elsewhere (the title) keeps the browser's native undo.
      if ((shortcut.id === "undo" || shortcut.id === "redo") && target && !target.closest(".math-input, [data-math-editor]")) {
        if (overlay || (target.closest("input, textarea, select") && !target.closest("[data-row]"))) return;
      }
      const typing = target?.closest("input, textarea, select, [contenteditable], .math-input");
      if (typing && !shortcut.whileTyping) return;
      // An action that does not apply here (Delete with nothing selected) leaves the key alone.
      if (shortcut.id === "list" || shortcut.id.startsWith("add-")) {
        setTray(size => size === "collapsed" ? "split" : size);
      }
      if (!runShortcut(shortcut.id)) return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", down, true);
    return () => window.removeEventListener("keydown", down, true);
  }, [setTray]);
}

/** A playing ticker runs its action on each display frame, but no sooner than its interval
 *  after the last run started, and never while the last run is still going. */
function useTicker() {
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
function useSliderPlayback() {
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
