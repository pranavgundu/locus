import { retry } from "./io/autosave";
import { saveGraphFile } from "./io/files";
import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { ExpressionTray, type TraySize } from "./components/expressions/Tray";
import { revealExpressionEditor, useMobileLayout, usesTouchKeypad } from "./components/mobile";
import { Toolbar } from "./components/Toolbar";
import { ExpressionList } from "./components/expressions/List";
import { Keypad } from "./components/Keypad";
import { Icon, TooltipProvider } from "./components/ui";
import { Plot2D } from "./graph/Plane";
import { LazyPlot3D } from "./graph/Lazy";
import { useGraph } from "./state/store";
import { retryScene, startSceneSync, useScene } from "./engine/scene";
import { failureText } from "./engine/slow";
import { engineLoading } from "./engine/backend";
import { useSliderPlayback, useTicker } from "./engine/loops";
import { match } from "./lib/shortcuts";
import { runShortcut } from "./lib/commands";
import { SlowNotice } from "./components/Slow";
import { Toast } from "./components/Toast";
import { PaletteDialog } from "./components/dialogs/Palette";
import { ShortcutsDialog } from "./components/dialogs/Shortcuts";
import { VersionHistoryDialog } from "./components/dialogs/History";
import { Embed } from "./components/Embed";
import { EMBED } from "./lib/embed";
import { Boundary, crashScreen } from "./components/Boundary";
import { RestoreOffer } from "./components/Restore";
import { UpdateOffer } from "./components/Update";
import { isPresenting, setPresenting, usePresenting } from "./state/present";
import { keysFor, runCommand } from "./lib/shortcuts";
import { focusLost, focusQuietly, rememberFocus } from "./lib/focus";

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
  useGraphFocus(mode, presenting);
  useFirstFocus(mobile);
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
        className="fixed left-[calc(8px+env(safe-area-inset-left))] top-[calc(8px+env(safe-area-inset-top))] z-40 rounded-[9px] border border-rule bg-paper/90 px-2.5 py-1 text-[0.8125rem] text-muted shadow-[0_1px_4px_rgb(0_0_0/0.06)] hover:text-text focus-visible:text-text pointer-coarse:min-h-11">
        Exit<span className="max-[360px]:hidden"> presentation</span></button>}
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
          </div>
          {failure && <div role="alert" className="border-t border-rule bg-chrome px-4 py-2 text-[0.8125rem] italic text-accent">{failureText(failure, engineLoading())} <button className="ml-1 underline" onClick={retryScene}>Retry</button></div>}
          {saveState.status !== "idle" && <div role="alert" className="border-t border-rule bg-chrome px-4 py-2 text-[0.8125rem] italic text-accent">{saveState.message ?? "Autosave could not save this graph. Save it as a file to keep it."} <button className="ml-1 underline" onClick={() => { void saveGraphFile(); }}>Save as a file</button> <button className="ml-2 underline" onClick={retry}>Try again</button></div>}
          {/* A strip of its own under the list and its messages: floating, it hid the start of whatever was at the bottom. */}
          {!keypad && !mobile && <div className="flex flex-none border-t border-rule-2 bg-chrome px-1.5 py-0.5">
            <button aria-label="Show keypad" title={`Keypad  ${keysFor("keypad")}`} onMouseDown={(e) => e.preventDefault()}
              onClick={(e) => {
                const held = document.activeElement === e.currentTarget;
                flushSync(() => useGraph.getState().toggleKeypad());
                if (held) document.querySelector<HTMLElement>('[aria-label="Hide keypad"]')?.focus();
              }}
              className="grid h-7 w-10 place-items-center rounded-md text-muted hover:bg-hover hover:text-text pointer-coarse:h-11 pointer-coarse:w-14">
              <Icon name="keypad" className="h-5 w-5" />
            </button>
          </div>}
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
            className="absolute -right-[3px] top-0 z-10 h-full w-[6px] cursor-col-resize touch-none hover:bg-rule/60 focus-visible:bg-[var(--highlight)] pointer-coarse:before:absolute pointer-coarse:before:inset-y-0 pointer-coarse:before:-left-1.5 pointer-coarse:before:-right-4 pointer-coarse:before:content-['']"
            onPointerDown={onDividerDown} onPointerMove={onDividerMove} onPointerUp={onDividerUp} onPointerCancel={() => { resize.current = null; }} />}
        </aside>
        <main data-plot className="relative min-h-0 min-w-0">{mode === "2d" ? <Plot2D /> : <LazyPlot3D />}<SlowNotice /><Toast /></main>
        {keypad && <Keypad mobile={mobile} />}
      </div>
      <ShortcutsDialog />
      <PaletteDialog />
      <VersionHistoryDialog />
    </TooltipProvider>
  );
}

/** Put the keyboard on the graph. The 3D graph's code may still be loading, so keep asking for a moment. */
function focusGraph(tries = 60) {
  runCommand("focus-graph");
  const graph = document.activeElement;
  if (graph instanceof HTMLElement && graph.closest("[data-plot]")) focusQuietly(graph, true);
  else if (tries > 0 && focusLost()) requestAnimationFrame(() => focusGraph(tries - 1));
}

/** The keyboard stays somewhere useful when what had it goes away: presenting hides the list and the toolbar,
 *  so the graph takes it until presenting ends, and switching between 2D and 3D replaces the graph itself. */
function useGraphFocus(mode: "2d" | "3d", presenting: boolean) {
  const back = useRef<ReturnType<typeof rememberFocus> | null>(null);
  const shown = useRef({ mode, onGraph: false });
  // Read while rendering: by the time an effect runs, the focused element is hidden or gone.
  if (presenting && !back.current) back.current = rememberFocus();
  if (shown.current.mode !== mode) shown.current = { mode, onGraph: !!document.activeElement?.closest("[data-plot]") };
  useEffect(() => { if (shown.current.onGraph && focusLost()) focusGraph(); }, [mode]);
  useEffect(() => {
    if (presenting) focusGraph();
    else if (back.current) { const restore = back.current; back.current = null; restore(true); }
  }, [presenting]);
}

/** A new, empty graph is ready to type in. On a phone that would open the keypad over the graph. */
function useFirstFocus(mobile: boolean) {
  useEffect(() => {
    const { rows, focusRow } = useGraph.getState();
    const [row] = rows;
    const blank = rows.length === 1 && row.kind === "expression" && !row.latex.trim();
    if (blank && !mobile && !usesTouchKeypad() && !isPresenting() && focusLost() && window.matchMedia("(pointer: fine)").matches) focusRow(row.id);
  }, []);
}

/** Shortcuts for the list and the toolbar, which presentation mode hides. */
const NEEDS_LIST = /^(?:settings|palette|keypad|list|style|hide|delete|duplicate|move-.*|add-.*|collapse-all|expand-all|select-all|remove-selected)$/;
/** Fields with an undo of their own; a checkbox, a slider or a list of choices has none. */
const TEXT_FIELD = "textarea, input:not([type=checkbox]):not([type=radio]):not([type=range]):not([type=color]):not([type=file])";

/** What an open dialog, popover or menu leaves to the app. Each keeps the keys it uses itself, and the shortcut that
 *  opened one closes it. `hold` keeps the browser from acting on the key instead (its own Save, Open and Find). */
function overlayLets(overlay: Element, id: string): "run" | "hold" | "leave" {
  if (overlay.closest<HTMLElement>("[data-command]")?.dataset.command === id) return "run";
  if (id === "save") return "run";
  const popover = overlay.closest(".locus-popover");
  if (popover && ["undo", "redo", "open", "help", "palette"].includes(id)) return "run";
  return ["open", "export", "help", "palette"].includes(id) ? "hold" : "leave";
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
      const overlay = target?.closest("[role=dialog], [role=menu], [role=listbox]");
      const allowed = overlay ? overlayLets(overlay, shortcut.id) : "run";
      if (allowed === "leave") return;
      if (allowed === "hold" || (isPresenting() && NEEDS_LIST.test(shortcut.id))) { e.preventDefault(); return; }
      // Undo and redo run the app's history, except in a plain text field outside the list (the title, a
      // setting), which keeps the browser's own.
      if ((shortcut.id === "undo" || shortcut.id === "redo") && target && !target.closest(".math-input, [data-math-editor]")
        && target.closest(TEXT_FIELD) && !target.closest("[data-row]")) return;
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
