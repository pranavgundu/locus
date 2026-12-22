import { useEffect, useRef, useState } from "react";
import { DEFAULT_TITLE, useGraph } from "../state/store";
import { exportBlob, exportPNG, exportSVG } from "../graph/exporter";
import { toDesmos } from "../io/todesmos";
import { GRAPH_FILE_EXTENSION, OLD_GRAPH_FILE_EXTENSION, openGraphFile, saveGraphFile } from "../io/files";
import { Icon, IconButton, Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger, Segmented, Tip } from "./ui";
import { GUIDE } from "../lib/guide";
import { copyLatex as writeLatexToClipboard } from "../io/clipboard";
import { shareGraph } from "../io/share";
import { EmbedDialog } from "./dialogs/Embed";
import { postNotice } from "../lib/notice";
import { useMobileLayout } from "./mobile";
import { isTauri } from "@tauri-apps/api/core";
import { ariaKeys, keysFor, registerCommand, runCommand, withKeys } from "../lib/shortcuts";
import { SettingsPopover } from "./Settings";
import { ClearDialog } from "./dialogs/Clear";
import { ImportDialog } from "./dialogs/Import";
import { togglePresenting } from "../state/present";
import { AnimateDialog } from "./dialogs/Animate";

export function Toolbar() {
  const mobile = useMobileLayout();
  const title = useGraph((s) => s.title);
  const mode = useGraph((s) => s.mode);
  const canUndo = useGraph((s) => s.past.length > 0);
  const canRedo = useGraph((s) => s.future.length > 0);
  const [importing, setImporting] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [embedding, setEmbedding] = useState(false);
  const [animating, setAnimating] = useState(false);

  const flash = (message: string | null) => { if (message) postNotice(message); };
  const copyLatex = async () => {
    flash(await writeLatexToClipboard(useGraph.getState().rows) ? "LaTeX copied." : "Could not copy LaTeX.");
  };
  const fileInput = useRef<HTMLInputElement>(null);
  const openFile = async (file: File | undefined) => {
    if (!file) return;
    flash(await openGraphFile(file));
  };
  const exportImage = async (format: "png" | "svg", scale?: number) => {
    flash(await (format === "png" ? exportPNG(scale ? { scale } : {}) : exportSVG()));
  };
  const exportDesmos = async () => {
    const { rows, settings, view, mode, camera } = useGraph.getState();
    const { state, dropped } = toDesmos({ rows, settings, view, mode, camera });
    if (!await exportBlob(new Blob([JSON.stringify(state, null, 2)], { type: "application/json" }), "desmos.json")) return;
    flash(dropped.length ? `Desmos JSON saved. Left out: ${dropped.join(", ")}.` : "Desmos JSON saved.");
  };
  const share = async () => flash(await shareGraph(mobile));
  const exportRef = useRef(exportImage);
  exportRef.current = exportImage;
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
    <header className="graph-toolbar col-span-full flex min-h-[2.875rem] flex-wrap items-center gap-1 border-b border-rule bg-chrome px-2 min-[680px]:pl-4">
      <span className="graph-brand text-[1.0625rem] max-[380px]:hidden">Locus</span>
      <input value={title} title={title} placeholder={DEFAULT_TITLE} aria-label="Graph title" spellCheck={false} onChange={(e) => useGraph.getState().setTitle(e.target.value)}
        // The name a graph starts with is there to be replaced. After the click that focused the field has placed its caret.
        onFocus={(e) => { const field = e.currentTarget; if (title === DEFAULT_TITLE) { field.select(); requestAnimationFrame(() => { if (document.activeElement === field && field.value === DEFAULT_TITLE) field.select(); }); } }}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing) e.currentTarget.blur(); }}
        className="graph-title mr-auto min-w-0 flex-1 max-w-[260px] truncate rounded bg-transparent px-1 py-0.5 text-[0.875rem] italic text-muted outline-none placeholder:text-muted hover:bg-hover focus:bg-paper focus:text-text" />
      <Segmented className="graph-mode" value={mode} onChange={(m) => useGraph.getState().setMode(m)} options={[{ value: "2d", label: "2D" }, { value: "3d", label: "3D" }]} />
      {!mobile && <>
        <Sep />
        {/* Not `disabled`: the last undo would take the keyboard away from the button being pressed. */}
        <Tip label={withKeys("Undo", "undo")}><IconButton label="Undo" aria-disabled={!canUndo} onClick={() => useGraph.getState().undo()}><Icon name="undo" /></IconButton></Tip>
        <Tip label={withKeys("Redo", "redo")}><IconButton label="Redo" aria-disabled={!canRedo} onClick={() => useGraph.getState().redo()}><Icon name="redo" /></IconButton></Tip>
        <Sep />
      </>}
      <SettingsPopover>
        <IconButton label="Graph settings"><Icon name="settings" /></IconButton>
      </SettingsPopover>
      {!mobile && <Tip label={withKeys("Present", "present")}><IconButton label="Present" onClick={togglePresenting} aria-keyshortcuts={ariaKeys("present")}><Icon name="present" /></IconButton></Tip>}
      <Menu>
        <Tip label="File"><MenuTrigger asChild><IconButton label="File"><Icon name="folder" /></IconButton></MenuTrigger></Tip>
        <MenuContent align="end">
          <MenuItem onSelect={saveGraphFile} hint={keysFor("save")} aria-keyshortcuts={ariaKeys("save")}>Save graph…</MenuItem>
          <MenuItem onSelect={() => fileInput.current?.click()} hint={keysFor("open")} aria-keyshortcuts={ariaKeys("open")}>Open graph…</MenuItem>
          <MenuItem onSelect={() => setImporting(true)}>Import from Desmos…</MenuItem>
          <MenuItem onSelect={() => runCommand("history")}>Version history…</MenuItem>
          <MenuSeparator />
          <MenuItem onSelect={() => setClearing(true)} hint={keysFor("clear")} aria-keyshortcuts={ariaKeys("clear")}>New graph…</MenuItem>
          {mobile && <><MenuSeparator /><MenuItem onSelect={togglePresenting}>Present</MenuItem><MenuItem onSelect={openGuideWindow}>Guide</MenuItem></>}
        </MenuContent>
      </Menu>
      <Menu>
        <Tip label="Export"><MenuTrigger asChild><IconButton label="Export"><Icon name="export" /></IconButton></MenuTrigger></Tip>
        <MenuContent align="end">
          <MenuItem onSelect={() => { void exportImage("png"); }} hint={keysFor("export")} aria-keyshortcuts={ariaKeys("export")}>Export image</MenuItem>
          <MenuItem onSelect={() => { void exportImage("png", 2); }}>Export 2x image</MenuItem>
          <MenuItem onSelect={() => { void exportImage("png", 4); }}>Export 4x image</MenuItem>
          <MenuItem onSelect={() => setAnimating(true)}>Export animation…</MenuItem>
          <MenuItem onSelect={() => { void exportImage("svg"); }} disabled={mode === "3d"} className="data-[disabled]:opacity-40">Export SVG</MenuItem>
          <MenuItem onSelect={() => { void exportDesmos(); }}>Export Desmos JSON</MenuItem>
          <MenuItem onSelect={() => { void share(); }}>Copy share link</MenuItem>
          <MenuItem onSelect={() => setEmbedding(true)}>Embed on a website…</MenuItem>
          <MenuItem onSelect={copyLatex}>Copy LaTeX</MenuItem>
        </MenuContent>
      </Menu>
      {!mobile && <Tip label="Help"><IconButton label="Help" onClick={() => { void openGuideWindow(); }} aria-keyshortcuts={ariaKeys("guide")}><Icon name="help" /></IconButton></Tip>}
      <input ref={fileInput} type="file" accept={`${GRAPH_FILE_EXTENSION},${OLD_GRAPH_FILE_EXTENSION},application/json`} className="hidden" aria-label="Open graph file"
        onChange={(e) => { void openFile(e.target.files?.[0]); e.target.value = ""; }} />
      <ImportDialog open={importing} onOpenChange={setImporting} />
      <ClearDialog open={clearing} onOpenChange={setClearing} />
      <EmbedDialog open={embedding} onOpenChange={setEmbedding} />
      <AnimateDialog open={animating} onOpenChange={setAnimating} />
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
