import { humanizeError } from "../lib/humanize-error";
import { useShallow } from "zustand/react/shallow";
import { memo, useCallback, useEffect, useRef, useState, type CSSProperties, type MutableRefObject, type ReactNode, type RefObject } from "react";
import { MathInput } from "./MathInput";
import { MathCell, focusMathCell, type CellMove } from "./MathCell";
import { fields, registerField } from "./fields";
import { StylePopover } from "./StylePopover";
import { value as formatValue, regression as formatRegression, variable, num, formatSliderBound, DESCRIBED } from "../lib/format";
import { Check, cn, Icon, IconButton, Menu, MenuContent, MenuItem, MenuTrigger, Range, Tip } from "./ui";
import { useGraph, visibleRows } from "../state/store";
import { useScene } from "../engine/scene";
import { boundLatex, boundText, drawsGraph, isIdentifier, takesBounds } from "../engine/document";
import { FIT_MODELS, followsTemplate, isFitModel, newTable, nextTableColumn, pasteTable, regressionLatex, residualLatex, type FitModel } from "../lib/table";
import { isAction, runAction } from "../engine/actions";
import { evaluateNumericInput } from "../engine/numeric-input";
import { sliderParts } from "../graph/points";
import { css } from "../graph/colors";
import { sliderDisplay, validSliderBounds } from "../state/sliders";
import type { Regression, SceneRow } from "../lib/types";
import { missingBaseCase } from "../lib/expr";
import { DEFAULT_DOMAIN, DEFAULT_SLIDER, IMAGE_FIELDS, MAX_MATRIX_SIZE, afterField, expression, matrixHalves, newId, newImage, newMatrix, nextInk, resizeMatrix, subtreeIds, type ExpressionRow, type FolderRow, type ImageField, type ImageRow, type NoteRow, type ParametricDomain, type Row, type TableRow } from "../state/model";
import { imageSource } from "../io/saved-graph";
import { imageFieldId } from "../engine/document";
import { GUIDE } from "../lib/guide";
import { registerCommand, withKeys } from "../lib/shortcuts";
import { currentRowId } from "../lib/shortcut-actions";
import { ShowWhenField } from "./ShowWhenField";



export function ExpressionList() {
  // Ids of the visible rows ("F" marks folders), shallow-equal across edits to row contents, so a
  // slider tick does not re-render the list; each row subscribes to its own row.
  const tagged = useGraph(useShallow((s) => visibleRows(s.rows).map((r) => (r.kind === "folder" ? "F" : "R") + r.id)));
  const shown = tagged.map((t) => ({ id: t.slice(1), kind: t[0] === "F" ? "folder" : "row" }));
  const [styleFor, setStyleFor] = useState<string | null>(null);
  const [drop, setDrop] = useState<{ before: string | null; folder?: string } | null>(null);
  const dropRef = useRef<typeof drop>(null);
  const list = useRef<HTMLDivElement>(null);

  // Numbers count every row but folder headers, as equation numbers would.
  let n = 0;
  const numbers = new Map(shown.map((r) => [r.id, r.kind === "folder" ? "" : String(++n)]));

  // Drag to reorder from the number column.
  const dragging = useRef<{ ids: string[]; startY: number; pointerId: number; active: boolean } | null>(null);
  // Stable callbacks: rows are memoized, so a keystroke re-renders only the edited row.
  const beginDrag = useCallback((id: string, y: number, pointerId: number) => {
    const { selection } = useGraph.getState();
    dragging.current = { ids: selection.includes(id) ? selection : [id], startY: y, pointerId, active: false };
  }, []);
  const setStyleOpen = useCallback((id: string, open: boolean) => setStyleFor(open ? id : null), []);
  useEffect(() => registerCommand("style", () => {
    const id = currentRowId();
    if (id && useGraph.getState().rows.find((r) => r.id === id)?.kind === "expression") setStyleFor((open) => (open === id ? null : id));
  }), []);
  useEffect(() => {
    const move = (e: PointerEvent) => {
      const d = dragging.current;
      if (!d || d.pointerId !== e.pointerId) return;
      if (!d.active && Math.abs(e.clientY - d.startY) < 5) return;
      d.active = true;
      document.body.style.cursor = "grabbing";
      const allRows = useGraph.getState().rows;
      // What moves: the dragged rows and everything inside the dragged folders.
      const moving = subtreeIds(allRows, d.ids);
      const hit = document.elementFromPoint(e.clientX, e.clientY);
      if (!hit || !list.current?.contains(hit)) {
        dropRef.current = null;
        setDrop(null);
        return;
      }
      const over = hit.closest<HTMLElement>("[data-row]");
      const overRow = over && allRows.find((r) => r.id === over.dataset.row);
      if (overRow?.kind === "folder" && !moving.has(overRow.id)) {
        // Dropping anywhere on a folder header moves the rows into that folder; folders nest.
        const idx = allRows.findIndex((r) => r.id === overRow.id);
        // The first row after the header that is not itself moving; one that moves would make the drop a no-op.
        const next = allRows.slice(idx + 1).find((r) => !moving.has(r.id));
        dropRef.current = { before: next?.id ?? null, folder: overRow.id };
      } else {
        const els = [...list.current!.querySelectorAll<HTMLElement>("[data-row]")];
        const target = els.find((el) => { const r = el.getBoundingClientRect(); return e.clientY < r.top + r.height / 2; });
        const row = target && allRows.find((r) => r.id === target.dataset.row);
        // Before a row is beside it, in the same folder; a folder cannot go inside itself.
        dropRef.current = row && moving.has(row.id) ? null : { before: row?.id ?? null, folder: row?.folder };
      }
      setDrop(dropRef.current);
    };
    const clear = () => {
      dragging.current = null;
      dropRef.current = null;
      document.body.style.cursor = "";
    };
    const finish = (e: PointerEvent) => {
      const d = dragging.current, target = dropRef.current;
      if (!d || d.pointerId !== e.pointerId) return;
      clear();
      setDrop(null);
      if (e.type === "pointerup" && d.active && target && list.current?.contains(document.elementFromPoint(e.clientX, e.clientY))) {
        useGraph.getState().moveRows(d.ids, target.before, target.folder);
      }
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", finish);
    addEventListener("pointercancel", finish);
    return () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", finish);
      removeEventListener("pointercancel", finish);
      if (dragging.current) clear();
    };
  }, []);
  const wasDrag = useCallback(() => !!dragging.current?.active, []);

  return (
    <div ref={list} className="expression-scroll paper-scroll flex min-h-0 flex-1 flex-col overflow-y-auto pb-16" onPointerDown={(e) => { if (e.target === e.currentTarget) useGraph.getState().clearSelection(); }}>
      <TickerBar />
      {shown.map((row) => (
        <div key={row.id} data-row={row.id} className="relative">
          {drop?.before === row.id && <div className="pointer-events-none absolute inset-x-0 -top-px z-10 h-[2px] bg-accent" />}
          <RowView id={row.id} number={numbers.get(row.id)!} styleOpen={styleFor === row.id} setStyleOpen={setStyleOpen}
            onGutterDown={beginDrag} wasDrag={wasDrag} />
        </div>
      ))}
      {drop && drop.before === null && <div className="h-[2px] bg-accent" />}
      <AddRow />
    </div>
  );
}

/** The graph's ticker: an action run over and over while it plays, at most once per interval. */
function TickerBar() {
  const ticker = useGraph((s) => s.settings.ticker);
  const interval = useGraph((s) => s.settings.tickerInterval);
  const running = useGraph((s) => s.tickerRunning);
  const error = useGraph((s) => s.tickerError);
  // Text being typed; null shows the stored value. An empty or invalid draft leaves the stored value alone.
  const [draft, setDraft] = useState<string | null>(null);
  useEffect(() => setDraft(null), [interval]);
  if (ticker === null) return null;
  const set = (patch: { ticker?: string | null; tickerInterval?: number }, key?: string) =>
    useGraph.getState().commit((s) => ({ settings: { ...s.settings, ...patch } }), key);
  return (
    <div className="border-b border-rule-2 bg-[color-mix(in_srgb,var(--highlight)_4%,transparent)]">
      <div className="flex items-center gap-2 px-2 py-1.5">
        <IconButton label={running ? "Pause ticker" : "Play ticker"} active={running} disabled={!running && !ticker.trim()}
          onClick={() => useGraph.setState({ tickerRunning: !running, tickerError: null })}>
          <Icon name={running ? "pause" : "play"} />
        </IconButton>
        <span className="text-[13px] italic text-muted">Ticker</span>
        <div className="min-w-0 flex-1 rounded border border-rule bg-graph px-1.5">
          <MathInput value={ticker} placeholder="a→a+1" onChange={(latex) => set({ ticker: latex }, "ticker")} />
        </div>
        <IconButton label="Remove ticker" onClick={() => { useGraph.setState({ tickerRunning: false }); set({ ticker: null }); }}><Icon name="close" /></IconButton>
      </div>
      <label className="flex items-center gap-2 px-2 pb-1.5 pl-[46px] text-[13px] text-muted">
        every
        <input type="number" min={0} step={10} value={draft ?? interval} aria-label="Ticker interval in milliseconds"
          onChange={(e) => {
            setDraft(e.target.value);
            const v = Number(e.target.value);
            if (e.target.value.trim() !== "" && Number.isFinite(v) && v >= 0) set({ tickerInterval: v }, "tickerInterval");
          }}
          onBlur={() => setDraft(null)}
          onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
          className="w-16 rounded border border-rule bg-graph px-1 text-right text-text outline-none focus:border-text" />
        ms (0: every frame)
      </label>
      {error && <div role="alert" className="px-2 pb-1.5 pl-[46px] text-[13px] italic text-accent">{error}</div>}
    </div>
  );
}

function AddRow() {
  const hasTicker = useGraph((s) => s.settings.ticker !== null);
  const add = (row: Row) => {
    const s = useGraph.getState();
    s.insertRow(row);
  };
  // The open menu keeps focus until it closes, so a row picked from it is focused then.
  const picked = useRef<string | null>(null);
  const pick = (row: Row) => { add(row); picked.current = row.id; };
  const rows = () => useGraph.getState().rows;
  const picker = useRef<HTMLInputElement>(null);
  useEffect(() => registerCommand("add-image", () => picker.current?.click()), []);
  const [imageError, setImageError] = useState<string | null>(null);
  const pickImage = async (file: File | undefined) => {
    if (!file) return;
    try {
      const { src, aspect } = await loadImage(file);
      setImageError(null);
      add(newImage(src, file.name.replace(/\.[^.]+$/, "") || "Image", aspect));
    } catch (e) {
      setImageError(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <div className="expression-add-area">
      <div className="expression-add flex items-center border-b border-rule-2">
        <input ref={picker} type="file" accept="image/*" hidden aria-hidden
          onChange={(e) => { void pickImage(e.target.files?.[0]); e.target.value = ""; }} />
        <button className="expression-add-primary flex-1 py-3 pl-[52px] text-left text-[15px] italic text-muted hover:text-text"
          title={withKeys("Add expression", "add-expression")}
          onClick={() => add(expression("", nextInk(rows())))}><Icon name="plus" className="expression-add-icon hidden" />Add expression</button>
        <Menu>
          <MenuTrigger asChild><IconButton label="Add an expression, note, folder, table, image or ticker" className="mr-2"><Icon name="chevron" /></IconButton></MenuTrigger>
          <MenuContent align="end" onCloseAutoFocus={(e) => { if (picked.current) { e.preventDefault(); useGraph.getState().focusRow(picked.current); picked.current = null; } }}>
            <MenuItem onSelect={() => pick(expression("", nextInk(rows())))}>Expression</MenuItem>
            <MenuItem onSelect={() => pick({ id: newId(), kind: "note", text: "" })}>Note</MenuItem>
            <MenuItem onSelect={() => pick({ id: newId(), kind: "folder", title: "Folder", collapsed: false, hidden: false })}>Folder</MenuItem>
            <MenuItem onSelect={() => pick(newTable(rows()))}>Table</MenuItem>
            <MenuItem onSelect={() => picker.current?.click()}>Image</MenuItem>
            <MenuItem disabled={hasTicker}
              onSelect={() => { if (useGraph.getState().settings.ticker === null) useGraph.getState().setSettings({ ticker: "" }); }}>Ticker</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {imageError && <div role="alert" className="border-b border-rule-2 px-3 py-1.5 pl-[52px] text-[13px] italic text-accent">{imageError}</div>}
    </div>
  );
}

/** Longest side kept for a placed picture. Graph images are saved inside the document
 *  (autosave and files), so a phone photo is scaled down to a size that still looks sharp
 *  on a large high-density screen. */
const MAX_IMAGE_SIDE = 2048;

/** Read a picture as a `data:` URL, scaling down very large bitmaps. */
async function loadImage(file: File): Promise<{ src: string; aspect: number }> {
  if (!file.type.startsWith("image/")) throw new Error(`${file.name} is not an image.`);
  const original = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error(`Could not read ${file.name}.`));
    reader.readAsDataURL(file);
  });
  const img = new Image();
  img.src = original;
  await img.decode().catch(() => { throw new Error(`Could not open ${file.name} as an image.`); });
  const { naturalWidth: w, naturalHeight: h } = img;
  if (!w || !h) throw new Error(`Could not read the dimensions of ${file.name}.`);
  const scale = Math.min(1, MAX_IMAGE_SIDE / Math.max(w, h));
  // Vector images stay as they are; they are small and stay sharp at any size.
  if (imageSource(original) && (scale === 1 || file.type === "image/svg+xml")) return { src: original, aspect: h / w };
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(w * scale));
  canvas.height = Math.max(1, Math.round(h * scale));
  canvas.getContext("2d")!.drawImage(img, 0, 0, canvas.width, canvas.height);
  // JPEG for photos; PNG keeps transparency for everything else.
  const src = file.type === "image/jpeg" ? canvas.toDataURL("image/jpeg", 0.9) : canvas.toDataURL("image/png");
  return { src, aspect: h / w };
}

type RowProps = { id: string; number: string; styleOpen: boolean; setStyleOpen: (id: string, open: boolean) => void; onGutterDown: (id: string, y: number, pointer: number) => void; wasDrag: () => boolean };

type BodyProps = Omit<RowProps, "id"> & { row: Row };

/** Rows by id, built once per rows array so each row's selector is O(1) instead of a scan. */
const rowIndexes = new WeakMap<Row[], Map<string, Row>>();
function rowById(rows: Row[], id: string) {
  let index = rowIndexes.get(rows);
  if (!index) rowIndexes.set(rows, (index = new Map(rows.map((r) => [r.id, r]))));
  return index.get(id);
}

/** Looks up its own row, so edits to other rows do not re-render it. */
const RowView = memo(function RowView({ id, ...props }: RowProps) {
  const row = useGraph((s) => rowById(s.rows, id));
  return row ? <RowBody row={row} {...props} /> : null;
});

const RowBody = memo(function RowBody({ row, number, styleOpen, setStyleOpen: setStyleFor, onGutterDown, wasDrag }: BodyProps) {
  const setStyleOpen = useCallback((open: boolean) => setStyleFor(row.id, open), [setStyleFor, row.id]);
  const selected = useGraph((s) => s.selection.includes(row.id));
  const dragged = useRef(false);
  // Undefined variables are an offer to add sliders, not an error.
  const error = useScene((s) => {
    const r = row.kind === "expression" && row.latex.trim() ? s.result?.rows.get(row.id) : undefined;
    return r?.error && !r.missing?.length ? humanizeError(r.error) : null;
  });
  const color = row.kind === "expression" ? row.color : row.kind === "table" ? row.columns[1]?.color : undefined;
  // A row hidden by its show-when condition (or a folder's) looks hidden too.
  const conditionHidden = useScene((s) => { const style = s.result?.doc.styles.get(row.id); return !!style?.when && style.hidden; });
  const hidden = (row.kind === "expression" || row.kind === "table") && (row.hidden || conditionHidden);
  // How many folders the row is inside; each level indents it a step.
  const depth = useGraph((s) => {
    let d = 0;
    for (let id = row.folder; id && d < 32; d++) id = s.rows.find((r) => r.id === id)?.folder;
    return d;
  });

  const activate = (e: React.MouseEvent) => {
    const s = useGraph.getState();
    if (e.shiftKey) { e.preventDefault(); return s.select(row.id, "range"); }
    if (e.metaKey || e.ctrlKey) { e.preventDefault(); return s.select(row.id, "toggle"); }
    if (row.kind === "folder") return s.updateRow(row.id, { collapsed: !row.collapsed });
    s.select(row.id, "replace");
  };

  const gutter = (
    <button type="button" tabIndex={0}
      aria-label={row.kind === "folder" ? `${row.collapsed ? "Expand" : "Collapse"} folder ${row.title}` : row.kind === "expression" ? `Style expression ${number}` : `Select row ${number}`}
      aria-expanded={row.kind === "folder" ? !row.collapsed : row.kind === "expression" ? styleOpen : undefined}
      aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
      title={row.kind === "folder" ? "Expand or collapse folder" : row.kind === "expression" ? "Style, drag to reorder" : "Drag to reorder"}
      className={cn("expression-gutter relative w-[38px] shrink-0 cursor-pointer touch-none select-none border-r border-rule-2 pt-[17px] text-center text-[13px] text-muted outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-text", error && "font-bold text-accent", styleOpen && "bg-[color-mix(in_srgb,var(--c)_12%,transparent)]")}
      style={{ "--c": color ? css(color) : "transparent" } as CSSProperties}
      onPointerDown={(e) => { if (e.button === 0) { dragged.current = false; onGutterDown(row.id, e.clientY, e.pointerId); } }}
      onPointerUp={() => { dragged.current = wasDrag(); }}
      onClick={(e) => { if (e.detail && dragged.current) e.preventDefault(); else activate(e); }}>
      <span className={cn("absolute inset-y-0 left-0", styleOpen ? "w-[5px]" : "w-[3px]")}
        style={{ background: color && !hidden ? "var(--c)" : "transparent", boxShadow: color && hidden ? "inset 0 0 0 1px var(--c)" : undefined }} />
      {row.kind === "folder" ? <Icon name="chevron" className={cn("mx-auto -mt-[6px] h-4 w-4 transition-transform", row.collapsed && "-rotate-90")} /> : error ? "!" : number}
    </button>
  );

  return (
    <div className={cn("group flex border-b border-rule-2 hover:bg-hover", selected && "bg-[color-mix(in_srgb,var(--highlight)_6%,transparent)] hover:bg-[color-mix(in_srgb,var(--highlight)_8%,transparent)]")}
      style={depth ? { paddingLeft: Math.min(depth, 8) * 12 } : undefined}>
      {row.kind === "expression" ? <StylePopover row={row} open={styleOpen} onOpenChange={setStyleOpen}>{gutter}</StylePopover> : gutter}
      <div className="min-w-0 flex-1 py-1.5 pl-3 pr-2">
        {row.kind === "expression" && <ExpressionBody row={row} error={error} />}
        {row.kind === "note" && <NoteBody row={row} />}
        {row.kind === "folder" && <FolderBody row={row} />}
        {row.kind === "table" && <TableBody row={row} />}
        {row.kind === "image" && <ImageBody row={row} />}
      </div>
      <button aria-label="Delete row" className="expression-delete mr-1 mt-2 grid h-7 w-7 shrink-0 place-items-center self-start rounded text-muted opacity-0 hover:bg-hover hover:text-text group-hover:opacity-100 focus-visible:opacity-100"
        onClick={() => useGraph.getState().removeRows([row.id])}>
        <Icon name="close" className="h-4 w-4" />
      </button>
    </div>
  );
});

/** Neighbouring editable rows, for Enter / arrows / Backspace on empty. */
function neighbour(id: string, dir: -1 | 1) {
  const rows = visibleRows(useGraph.getState().rows).filter((r) => r.kind === "expression");
  const i = rows.findIndex((r) => r.id === id);
  return rows[i + dir]?.id;
}

/** A bare name or nothing in front of the grid: the grid already shows the value, so it is not repeated below. */
const plainMatrix = (row: ExpressionRow) => !!row.matrix && /^([A-Za-z](_\{?\w+\}?)?=)?$/.test(row.latex.trim()) && !row.matrixAfter?.trim();
/** The editor id of the field after a row's matrix grid. */
/** Put the caret in a row's first or last matrix cell. */
function focusCell(id: string, which: "first" | "last") {
  const cells = document.querySelectorAll<HTMLElement>(`[data-matrix="${id}"] [data-cell]`);
  focusMathCell(which === "first" ? cells[0] : cells[cells.length - 1], which === "first" ? "start" : "end");
}

/** What a row's editor shows from its scene result. Geometry is replaced on every
 * camera move and refinement pass; rows re-render only when this summary changes. */
type SceneSummary = Pick<SceneRow, "value" | "error" | "missing" | "parameter" | "regression"> & {
  drawn: boolean;
  complexHelp?: "view" | "height";
};
const sameStrings = (a: string[], b: string[]) => a === b || (a.length === b.length && a.every((x, i) => x === b[i]));
function useSceneSummary(id: string): SceneSummary | undefined {
  const last = useRef<SceneSummary | undefined>(undefined);
  return useScene((s) => {
    const row = s.result?.rows.get(id);
    if (!row) return (last.current = undefined);
    const graph = row.graph;
    const drawn = !!graph && (!!graph.surface_mesh || Object.entries(graph).some(([k, g]) => k !== "id" && k !== "quality" && (Array.isArray(g) ? g.length > 0 : k === "data_plot" && !!g)));
    const visibleComplexFunction = row.complex_function && !s.result?.doc.styles.get(id)?.hidden;
    const complexHelp = visibleComplexFunction ? (s.result?.mode === "2d" ? "view" : drawn ? undefined : "height") : undefined;
    const prev = last.current, missing = row.missing ?? [];
    if (prev && prev.value === row.value && prev.error === row.error && prev.parameter === row.parameter
      && prev.regression === row.regression && prev.drawn === drawn && prev.complexHelp === complexHelp && sameStrings(prev.missing, missing)) return prev;
    return (last.current = { value: row.value, error: row.error, missing, parameter: row.parameter, regression: row.regression, drawn, complexHelp });
  });
}

function ExpressionBody({ row, error }: { row: ExpressionRow; error: string | null }) {
  const settings = useGraph((s) => s.settings);
  const scene = useSceneSummary(row.id);
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => { if (focus) fields.get(row.id)?.focus(focus.atEnd); }, [focus]);

  const slider = sliderParts(row.latex);
  const v = scene?.value;
  const literal = /^([A-Za-z](_\{?\w+\}?)?=)?(\\left[\[(][-\d.,\s]*\\right[\])]|-?[\d.]+)$/.test(row.latex.trim());
  // Definitions show what they evaluate to (`c=3×10⁸` → 300000000) unless the right side already is that value.
  const definition = /^[A-Za-z](_\{?\w+\}?)?=/.test(row.latex.trim()) && !/^[xy]=/.test(row.latex.trim());
  const showValue = (!slider || row.noSlider) && v && v.type !== "undefined" && !literal && !plainMatrix(row)
    && (!drawsGraph(row.latex, v.type) || definition || ["point", "point3", "list", "matrix", "complex", "angle", ...DESCRIBED].includes(v.type));
  const points = v?.type === "list" ? pointCount(v) : null;
  const text = !showValue ? "" : points !== null && points > 3 ? `${points} points` : formatValue(v, settings);
  // Desmos' hint for an expression in both x and y: it neither evaluates nor graphs without a relation.
  const drawn = !!scene?.drawn;
  const needsRelation = !!scene && !scene.value && !scene.error && !scene.missing?.length && !drawn && !isAction(row.latex)
    && /(^|[^a-zA-Z\\])x/.test(row.latex) && /(^|[^a-zA-Z\\])y/.test(row.latex) && !/[=<>~]|\\(?:le|ge)(?![a-zA-Z])/.test(row.latex);
  const missing = (scene?.missing ?? []).filter((m) => /^[A-Za-z](_\w+)?$/.test(m) && !["x", "y", "z", "t", "r", "theta"].includes(m));
  // A recursive definition needs somewhere to start, as Desmos points out.
  const baseCase = useGraph((s) => missingBaseCase(row.latex, () => s.rows.flatMap((r) => (r.kind === "expression" && r.id !== row.id ? [r.latex] : []))));
  const valueText = text && v ? (DESCRIBED.has(v.type) || /^\d+ points$/.test(text) ? text : `= ${text}`) : "";
  const inlineValue = valueText && v && ["number", "bool", "complex", "angle"].includes(v.type) ? valueText : "";
  const blockValue = inlineValue ? "" : valueText;

  const grab = useRef(false);
  const shared = {
    angleMode: settings.angleMode,
    placeholder: "",
    onFocus: () => { const s = useGraph.getState(); s.setActive(row.id); if (!s.selection.includes(row.id) || s.selection.length > 1) s.select(row.id, "replace"); },
    onBlur: () => useGraph.getState().active === row.id && useGraph.getState().setActive(null),
    onEnter: () => { const s = useGraph.getState(); s.insertRow(expression("", nextInk(s.rows)), row.id); },
    onMove: (dir: "up" | "down") => { const id = neighbour(row.id, dir === "up" ? -1 : 1); if (id) useGraph.getState().focusRow(id, dir === "down" ? false : true); },
  };
  // The field after a matrix grid is its own editor: it tracks its own focus, so the keypad and
  // its actions land on the cell after the grid rather than on the expression before it.
  const sharedAfter = {
    ...shared,
    onFocus: () => { const s = useGraph.getState(); s.setActive(afterField(row.id)); if (!s.selection.includes(row.id) || s.selection.length > 1) s.select(row.id, "replace"); },
    onBlur: () => useGraph.getState().active === afterField(row.id) && useGraph.getState().setActive(null),
    onChange: (latex: string) => useGraph.getState().updateRow(row.id, { matrixAfter: latex || undefined }, `type-after:${row.id}`),
  };

  return (
    <>
      <div className={cn("expression-edit-line flex min-w-0", row.matrix ? "items-center gap-1" : "items-start gap-3")}>
        <div className={row.matrix ? "min-w-[1.75rem] shrink-0" : "min-w-0 flex-1"}>
          <MathInput
            {...shared}
            value={row.latex}
            handle={registerField(row.id)}
            onChange={(latex) => useGraph.getState().updateRow(row.id, { latex }, `type:${row.id}`)}
            onTable={() => { const s = useGraph.getState(); s.replaceRow(row.id, newTable(s.rows.filter((r) => r.id !== row.id))); }}
            // The typed word becomes a grid where it stands: `tan(matrix` puts the grid inside the brackets.
            onMatrix={row.matrix ? undefined : (before, after, rows, cols) => {
              const [latex, rest] = matrixHalves(before, after);
              grab.current = true;
              useGraph.getState().updateRow(row.id, { latex, matrix: newMatrix(rows, cols), matrixAfter: rest || undefined });
            }}
            onExit={(side, deleting) => { if (row.matrix && side === "right" && !deleting) focusCell(row.id, "first"); }}
            onDeleteEmpty={() => {
              if (row.matrix) return;
              const prev = neighbour(row.id, -1) ?? neighbour(row.id, 1);
              useGraph.getState().removeRows([row.id]);
              if (prev) useGraph.getState().focusRow(prev);
            }}
          />
        </div>
        {row.matrix && <MatrixEditor row={row} grab={grab} />}
        {row.matrix && (
          <div className="min-w-[1rem] flex-1">
            <MathInput
              {...sharedAfter}
              value={row.matrixAfter ?? ""}
              handle={registerField(afterField(row.id))}
              onExit={(side) => { if (side === "left") focusCell(row.id, "last"); }}
              onDeleteEmpty={() => focusCell(row.id, "last")}
            />
          </div>
        )}
        {inlineValue && <div className={cn("expression-inline-value mt-[7px] shrink-0 whitespace-nowrap text-[15px] text-muted", row.matrix && "ml-2")}>{inlineValue}</div>}
      </div>
      {slider && !row.noSlider && <SliderControl row={row} name={slider.name} value={slider.value} />}
      {scene?.parameter && takesBounds(row.latex, scene.parameter) && <DomainControl row={row} parameter={scene.parameter} />}
      {isAction(row.latex) && <ActionButton row={row} />}
      {v?.type === "matrix" && showValue ? <MatrixView rows={v.value as number[][]} />
        : blockValue && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[15px] text-muted">{blockValue}</div>}
      {(scene?.regression || (row.regression && /\\sim|~/.test(row.latex))) && <RegressionPanel row={row} fit={scene?.regression} />}
      {error && !missing.length && row.latex.trim() && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[13px] italic text-accent">{prettyError(error)}</div>}
      {scene?.complexHelp === "view" && !error && !missing.length && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[13px]">
          <button className="rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
            onClick={() => useGraph.getState().setMode("3d")}>
            View in 3D
          </button>
        </div>
      )}
      {scene?.complexHelp === "height" && !error && !missing.length && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[13px] italic text-muted">
          For complex output, <a className="underline hover:text-text" href={`${GUIDE}complex/`} target="_blank" rel="noopener">choose a real height</a>.
        </div>
      )}
      {baseCase && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[13px]">
          <button className="rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
            onClick={() => { const s = useGraph.getState(); s.insertRow(expression(baseCase, nextInk(s.rows)), row.id, true); }}>
            Add base case
          </button>
        </div>
      )}
      {needsRelation && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[13px] italic text-muted">Try adding an equals sign to turn this into an equation.</div>}
      {missing.length > 0 && (
        <div className="-mt-0.5 mb-1 ml-0.5 flex flex-wrap items-center gap-1.5 text-[13px] text-muted">
          <span className="italic">add slider:</span>
          {missing.map((m) => (
            <button key={m} className="rounded border border-rule px-1.5 py-px italic hover:bg-hover hover:text-text"
              onClick={() => { const s = useGraph.getState(); s.insertRow(expression(`${m}=1`, nextInk(s.rows), { slider: { ...DEFAULT_SLIDER } }), row.id, false); }}>
              {m.replace(/_(\w+)/, "₍$1₎")}
            </button>
          ))}
        </div>
      )}
    </>
  );
}

function ActionButton({ row }: { row: ExpressionRow }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="-mt-0.5 mb-1 ml-0.5 flex items-center gap-2 text-[13px]">
      <button className="flex items-center gap-1 rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
        onClick={() => runAction(row).then(() => setError(null), (e) => setError(prettyError(e instanceof Error ? e.message : String(e))))}>
        <Icon name="play" className="h-3 w-3" /> Run
      </button>
      {error && <span className="italic text-accent">{error}</span>}
    </div>
  );
}

/** The row's typed matrix: a bracketed grid of cells, navigated like a table, resized by dragging its corner. */
function MatrixEditor({ row, grab }: { row: ExpressionRow; grab: MutableRefObject<boolean> }) {
  const stored = row.matrix!;
  // While the corner is dragged the grid previews the new size; the row is written once on release, as one undo step.
  const [preview, setPreview] = useState<{ rows: number; cols: number } | null>(null);
  const m = preview ? resizeMatrix(stored, preview.rows, preview.cols) : stored;
  const grid = useRef<HTMLDivElement>(null);
  const cell = (i: number, j: number) => grid.current?.querySelector<HTMLElement>(`[data-cell="${i}:${j}"]`);
  const go = (i: number, j: number, at: "start" | "end" = "end") => focusMathCell(cell(i, j), at);
  useEffect(() => { if (grab.current) { grab.current = false; requestAnimationFrame(() => go(0, 0)); } }, []);
  const setCell = (i: number, j: number, text: string) => useGraph.getState().updateRow(row.id, {
    matrix: { ...m, cells: m.cells.map((r, a) => (a === i ? r.map((c, b) => (b === j ? text : c)) : r)) },
  }, `cell:${row.id}:${i}:${j}`);
  const leave = (dir: -1 | 1) => { const id = neighbour(row.id, dir); if (id) useGraph.getState().focusRow(id, dir === -1); };
  const move = (i: number, j: number, to: CellMove): boolean => {
    const last = i === m.rows - 1;
    switch (to) {
      case "enter":
        if (!last) go(i + 1, j);
        else { const s = useGraph.getState(); s.insertRow(expression("", nextInk(s.rows)), row.id); }
        return true;
      case "enter-up": if (i > 0) go(i - 1, j); return true;
      case "down": if (!last) go(i + 1, j); else leave(1); return true;
      case "up": if (i > 0) go(i - 1, j); else leave(-1); return true;
      case "left":
        if (j > 0) go(i, j - 1);
        else if (i > 0) go(i - 1, m.cols - 1);
        else fields.get(row.id)?.focus(true);
        return true;
      case "right":
        if (j < m.cols - 1) go(i, j + 1, "start");
        else if (!last) go(i + 1, 0, "start");
        else fields.get(afterField(row.id))?.focus("start");
        return true;
      case "next": case "previous": {
        const n = i * m.cols + j + (to === "previous" ? -1 : 1);
        if (n < 0 || n >= m.rows * m.cols) return false;
        go(Math.floor(n / m.cols), n % m.cols);
        return true;
      }
    }
  };
  const deleteEmpty = (i: number, j: number) => {
    if (i === 0 && j === 0 && m.cells.every((r) => r.every((c) => c.trim() === ""))) {
      // Backspacing out of an untouched grid takes it away, joining what was either side of it.
      useGraph.getState().updateRow(row.id, { latex: row.latex + (row.matrixAfter ?? ""), matrix: undefined, matrixAfter: undefined });
      useGraph.getState().focusRow(row.id);
    } else move(i, j, "left");
  };
  return (
    <div className="flex min-w-0 max-w-full items-end" data-matrix={row.id}>
    <div className="paper-scroll min-w-0 overflow-x-auto" aria-label={`${m.rows} by ${m.cols} matrix`}>
      <div className="relative px-2.5 py-1">
        <span className="absolute inset-y-0 left-0 w-[6px] border-y border-l border-current" />
        <span className="absolute inset-y-0 right-0 w-[6px] border-y border-r border-current" />
        <div ref={grid} role="grid" className="grid gap-1" style={{ gridTemplateColumns: `repeat(${m.cols}, minmax(3rem, max-content))` }}>
          {m.cells.flatMap((r, i) => r.map((text, j) => (
            // Each cell is lightly shaded so the grid reads as separate entries, even when empty.
            <MathCell key={`${i}:${j}`} cell={`${i}:${j}`} label={`Row ${i + 1}, column ${j + 1}`} value={text}
              onChange={(latex) => setCell(i, j, latex)} onMove={(to) => move(i, j, to)} onDeleteEmpty={() => deleteEmpty(i, j)}
              className="matrix-cell rounded-[4px] bg-[color-mix(in_srgb,var(--text)_7%,transparent)] hover:bg-[color-mix(in_srgb,var(--text)_11%,transparent)] focus-within:bg-graph focus-within:shadow-[inset_0_0_0_1px_var(--rule)]" />
          )))}
        </div>
      </div>
    </div>
    <MatrixCorner grid={grid} matrix={m} onPreview={setPreview}
      onResize={(rows, cols) => { setPreview(null); if (rows !== stored.rows || cols !== stored.cols) useGraph.getState().updateRow(row.id, { matrix: resizeMatrix(stored, rows, cols) }); }} />
    </div>
  );
}

const clampSize = (n: number) => Math.max(1, Math.min(MAX_MATRIX_SIZE, n));

/**
 * The grip at a matrix's bottom-right corner. Dragging it adds or removes a row
 * or column each time the pointer travels one cell's pitch (measured from the
 * grid, so it follows font size and zoom); arrow keys do the same one step at a time.
 */
function MatrixCorner({ grid, matrix, onPreview, onResize }: {
  grid: RefObject<HTMLDivElement | null>;
  matrix: { rows: number; cols: number };
  onPreview: (size: { rows: number; cols: number } | null) => void;
  onResize: (rows: number, cols: number) => void;
}) {
  const drag = useRef<{ x: number; y: number; rows: number; cols: number; dx: number; dy: number; size: { rows: number; cols: number } } | null>(null);
  const [dragging, setDragging] = useState(false);
  const end = (commit: boolean) => {
    const d = drag.current;
    drag.current = null;
    setDragging(false);
    if (!d) return;
    if (commit) onResize(d.size.rows, d.size.cols);
    else onPreview(null);
  };
  return (
    <div className="relative mb-[-3px] ml-px shrink-0 self-end">
      <button type="button" tabIndex={0}
        aria-label={`Resize matrix, ${matrix.rows} by ${matrix.cols}. Drag, or use the arrow keys`}
        title="Drag to resize"
        className={cn("flex h-4 w-4 cursor-nwse-resize touch-none items-end justify-end rounded-sm text-muted outline-none hover:text-text focus-visible:text-text focus-visible:ring-1 focus-visible:ring-rule", dragging ? "text-text" : "opacity-60 hover:opacity-100 focus-visible:opacity-100")}
        onPointerDown={(e) => {
          const box = grid.current?.getBoundingClientRect();
          if (e.button !== 0 || !box) return;
          e.preventDefault();
          e.stopPropagation();
          const style = getComputedStyle(grid.current!);
          const gapX = parseFloat(style.columnGap) || 0, gapY = parseFloat(style.rowGap) || 0;
          drag.current = {
            x: e.clientX, y: e.clientY, rows: matrix.rows, cols: matrix.cols,
            dx: (box.width + gapX) / matrix.cols, dy: (box.height + gapY) / matrix.rows,
            size: { rows: matrix.rows, cols: matrix.cols },
          };
          e.currentTarget.setPointerCapture(e.pointerId);
          setDragging(true);
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d) return;
          const size = { rows: clampSize(Math.round(d.rows + (e.clientY - d.y) / d.dy)), cols: clampSize(Math.round(d.cols + (e.clientX - d.x) / d.dx)) };
          if (size.rows === d.size.rows && size.cols === d.size.cols) return;
          d.size = size;
          onPreview(size);
        }}
        onPointerUp={() => end(true)}
        onPointerCancel={() => end(false)}
        onKeyDown={(e) => {
          const step = { ArrowRight: [0, 1], ArrowLeft: [0, -1], ArrowDown: [1, 0], ArrowUp: [-1, 0] }[e.key];
          if (!step) return;
          e.preventDefault();
          onResize(clampSize(matrix.rows + step[0]), clampSize(matrix.cols + step[1]));
        }}>
        <svg viewBox="0 0 10 10" className="h-2.5 w-2.5" aria-hidden="true">
          <path d="M9 1 1 9M9 5 5 9" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" fill="none" />
        </svg>
      </button>
      {dragging && (
        <span className="pointer-events-none absolute left-full top-full ml-1 whitespace-nowrap rounded bg-graph px-1 text-[12px] tabular-nums text-muted shadow-sm">
          {matrix.rows}×{matrix.cols}
        </span>
      )}
    </div>
  );
}

/** A matrix result set as a bracketed grid, columns aligned on the decimal point. */
function MatrixView({ rows }: { rows: number[][] }) {
  const settings = useGraph((s) => s.settings);
  const shown = rows.slice(0, 12).map((r) => r.slice(0, 12));
  const clipped = rows.length > 12 || (rows[0]?.length ?? 0) > 12;
  return (
    <div className="-mt-0.5 mb-1 ml-0.5 flex items-center gap-1.5 text-[15px] text-muted">
      <span>=</span>
      <div className="paper-scroll max-w-full overflow-x-auto">
        <div className="relative px-1.5 py-0.5">
          <span className="absolute inset-y-0 left-0 w-[5px] border-y border-l border-current" />
          <span className="absolute inset-y-0 right-0 w-[5px] border-y border-r border-current" />
          <table>
            <tbody>
              {shown.map((r, i) => (
                <tr key={i}>{r.map((x, j) => <td key={j} className="px-1.5 text-right tabular-nums leading-snug">{num(x, settings)}</td>)}</tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
      {clipped && <span className="text-[13px] italic">{rows.length}×{rows[0]?.length}</span>}
    </div>
  );
}

/** Engine messages, rephrased for someone typing math: no byte offsets, and a hint for the usual slips. */
const HINTS: [RegExp, string][] = [
  [/expected 'in' or '='/, "Give each “for” variable its list, like i=[1...10], separated by commas"],
  [/expected a value/, "Something is missing: an operator needs a value on both sides"],
  [/expected '\)'|expected '\]'|unbalanced|mismatched/i, "A bracket is missing its partner"],
  [/expected '='/, "Write substitutions as name=value"],
  [/too many operators|exceeded its work limit/, "This is too large to compute"],
];
function prettyError(e: string) {
  const hint = HINTS.find(([re]) => re.test(e));
  if (hint) return hint[1];
  const s = e.replace(/ in graph expression$/, "").replace(/ at byte \d+/g, "").replace(/'([^']+)'/g, "“$1”");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** All points in a (possibly nested) list, for "100 points" instead of printing them. */
function pointCount(v: { type: string; value?: unknown }): number | null {
  if (v.type === "point" || v.type === "point3") return 1;
  if (v.type !== "list") return null;
  let n = 0;
  for (const x of v.value as { type: string; value?: unknown }[]) {
    const c = pointCount(x);
    if (c === null) return null;
    n += c;
  }
  return n;
}

/** Play starts every selected slider together, so paired parameters move in step. */
function togglePlay(row: ExpressionRow) {
  const s = useGraph.getState();
  const group = s.selection.includes(row.id) ? s.selection : [row.id];
  const playing = !row.playing;
  s.commit((st) => ({ rows: st.rows.map((r) => (group.includes(r.id) && r.kind === "expression" && sliderParts(r.latex) && !r.noSlider ? { ...r, playing } : r)) }));
}

function SliderControl({ row, name, value }: { row: ExpressionRow; name: string; value: number }) {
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
      const parts = r.kind === "expression" && r.id !== row.id ? sliderParts(r.latex) : null;
      if (parts) scope[parts.name] = parts.value;
    }
    const next = text.trim() ? await evaluateNumericInput(text, settings, scope) : 0;
    if (next === null || id !== revision.current[key]) return;
    const state = useGraph.getState();
    const live = state.rows.find(r => r.id === row.id);
    if (live?.kind !== "expression" || sliderParts(live.latex)?.name !== name) return;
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

function DomainControl({ row, parameter }: { row: ExpressionRow; parameter: string }) {
  const d = row.domain ?? DEFAULT_DOMAIN;
  const name = parameter === "theta" ? "θ" : parameter;
  const bound = (key: keyof ParametricDomain) => (text: string) =>
    useGraph.getState().updateRow(row.id, { domain: { ...d, [key]: boundLatex(text) || DEFAULT_DOMAIN[key] } });
  return (
    <div className="mb-1 ml-0.5 mt-0.5 flex items-center gap-1 text-[13px] text-muted" aria-label="Parameter bounds">
      <BoundInput value={boundText(d.min)} onCommit={bound("min")} label={`${name} minimum`} />
      <span>≤ <i>{name}</i> ≤</span>
      <BoundInput value={boundText(d.max)} onCommit={bound("max")} label={`${name} maximum`} />
    </div>
  );
}

function BoundInput({ value, editValue = value, onCommit, label, align, placeholder }: { value: string; editValue?: string; onCommit: (v: string) => void; label: string; align?: "right"; placeholder?: string }) {
  const [editing, setEditing] = useState<string | null>(null);
  if (editing === null) return <button aria-label={label} className="rounded px-1 italic hover:bg-hover hover:text-text" onClick={() => setEditing(editValue)}>{value || placeholder}</button>;
  return (
    <input autoFocus aria-label={label} placeholder={placeholder} value={editing} onFocus={(e) => e.target.select()} onChange={(e) => setEditing(e.target.value)}
      onBlur={() => { if (editing !== editValue) onCommit(editing); setEditing(null); }}
      onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); if (e.key === "Escape") setEditing(null); }}
      className={cn("w-16 rounded border border-rule bg-graph px-1 text-[13px] outline-none", align === "right" && "text-right")} />
  );
}

function NoteBody({ row }: { row: NoteRow }) {
  const ref = useRef<HTMLTextAreaElement>(null);
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => { if (focus) ref.current?.focus(); }, [focus]);
  useEffect(() => {
    const el = ref.current!;
    const fit = () => { el.style.height = "0"; el.style.height = `${el.scrollHeight}px`; };
    fit();
    if (typeof ResizeObserver === "undefined") return;
    // Re-fit when the width changes (divider drag, rotation), not on our own height changes.
    let width = el.clientWidth;
    const observer = new ResizeObserver(() => { if (el.clientWidth !== width) { width = el.clientWidth; fit(); } });
    observer.observe(el);
    return () => observer.disconnect();
  }, [row.text]);
  return (
    <textarea ref={ref} rows={1} value={row.text} placeholder="Note"
      onChange={(e) => useGraph.getState().updateRow(row.id, { text: e.target.value }, `note:${row.id}`)}
      className="block w-full resize-none bg-transparent py-2 text-[15px] italic leading-snug text-muted outline-none placeholder:text-muted/60" />
  );
}

const IMAGE_LABELS: Record<ImageField, string> = { center: "center", width: "width", height: "height", angle: "angle", opacity: "opacity" };

/** A placed picture: its placement fields are expressions, so they can follow sliders. */
function ImageBody({ row }: { row: ImageRow }) {
  const errors = useScene((s) => IMAGE_FIELDS.map((f) => {
    const r = s.result?.rows.get(imageFieldId(row.id, f));
    return r?.error && row[f].trim() ? `${IMAGE_LABELS[f]}: ${humanizeError(r.error)}` : null;
  }).filter(Boolean).join("; "));
  const update = (patch: Partial<ImageRow>, key?: string) => useGraph.getState().updateRow(row.id, patch, key);
  return (
    <div className="py-1">
      <div className="flex items-center gap-2">
        <img src={row.src} alt="" className={cn("h-10 w-10 shrink-0 rounded border border-rule object-contain", row.hidden && "opacity-40")} />
        <input value={row.name} aria-label="Image name" onChange={(e) => update({ name: e.target.value }, `image:${row.id}:name`)}
          className="min-w-0 flex-1 bg-transparent py-1 text-[15px] italic text-muted outline-none focus:text-text" />
        <Tip label={row.foreground ? "Drawn over graphs" : "Drawn under graphs"}>
          <button className={cn("rounded px-1.5 py-0.5 text-[12px] text-muted hover:bg-hover hover:text-text", row.foreground && "text-text")}
            onClick={() => update({ foreground: !row.foreground || undefined })}>{row.foreground ? "front" : "back"}</button>
        </Tip>
        <IconButton label={row.hidden ? "Show image" : "Hide image"} className="h-7 w-7" onClick={() => update({ hidden: !row.hidden })}>
          <Icon name={row.hidden ? "eyeOff" : "eye"} className="h-4 w-4" />
        </IconButton>
      </div>
      <div className="mt-1 grid grid-cols-[auto_1fr] items-center gap-x-2 gap-y-0.5 text-[13px] text-muted">
        {IMAGE_FIELDS.map((f) => (
          <label key={f} className="contents">
            <span className="italic">{IMAGE_LABELS[f]}</span>
            <div className="min-w-0 rounded border border-rule bg-graph px-1.5">
              <MathInput value={row[f]} onChange={(latex) => update({ [f]: latex }, `image:${row.id}:${f}`)} />
            </div>
          </label>
        ))}
      </div>
      {errors && <div role="alert" className="mt-1 text-[13px] italic text-accent">{errors}</div>}
    </div>
  );
}

function FolderBody({ row }: { row: FolderRow }) {
  const ref = useRef<HTMLInputElement>(null);
  // The show-when field stays open while the folder has a condition.
  const [conditionOpen, setConditionOpen] = useState(false);
  const showCondition = conditionOpen || !!row.showWhen;
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => { if (focus) { ref.current?.focus(); ref.current?.select(); } }, [focus]);
  // Enter starts the folder's first expression, opening it if collapsed. Its default is
  // prevented, or it would carry on into the new expression and add another.
  const enter = () => {
    const s = useGraph.getState();
    if (row.collapsed) s.updateRow(row.id, { collapsed: false });
    s.insertRow(expression("", nextInk(s.rows)), row.id);
  };
  return (
    <>
    <div className="flex items-center gap-1">
      <input ref={ref} value={row.title} aria-label="Folder title" onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); enter(); } }}
        onChange={(e) => useGraph.getState().updateRow(row.id, { title: e.target.value }, `folder:${row.id}`)}
        className="min-w-0 flex-1 bg-transparent py-1.5 text-[16px] italic text-muted outline-none focus:text-text" />
      <button aria-label="Show folder when" aria-expanded={showCondition} title="Show the folder only while a condition is true"
        onClick={() => { if (showCondition && !row.showWhen) setConditionOpen(false); else setConditionOpen(true); }}
        className={cn("h-7 rounded px-1.5 text-[13px] italic hover:bg-hover", showCondition ? "text-text" : "text-muted")}>if</button>
      <IconButton label={row.hidden ? "Show folder" : "Hide folder"} className="h-7 w-7" onClick={() => useGraph.getState().updateRow(row.id, { hidden: !row.hidden })}>
        <Icon name={row.hidden ? "eyeOff" : "eye"} className="h-4 w-4" />
      </IconButton>
    </div>
    {showCondition && <div className="flex items-start gap-2 pb-1 pr-8 text-[13px]">
      <span className="pt-0.5 italic text-muted">show when</span>
      <ShowWhenField row={row} className="min-w-0 flex-1" autoFocus={conditionOpen && !row.showWhen} />
    </div>}
    </>
  );
}

function TableBody({ row }: { row: TableRow }) {
  const update = (columns: TableRow["columns"], coalesce?: string) => useGraph.getState().updateRow(row.id, { columns }, coalesce);
  const table = useRef<HTMLTableElement>(null);
  const [pasteError, setPasteError] = useState<string | null>(null);
  const height = Math.max(2, ...row.columns.map((c) => c.values.length));
  // Always one empty row at the bottom to type into.
  const lastFilled = row.columns.some((c) => (c.values[height - 1] ?? "").trim() !== "");
  const rowsShown = lastFilled ? height + 1 : height;
  const setCell = (ci: number, ri: number, v: string) => {
    update(row.columns.map((c, i) => {
      if (i !== ci) return c;
      const values = [...c.values];
      while (values.length <= ri) values.push("");
      values[ri] = v;
      return { ...c, values };
    }), `cell:${row.id}:${ci}:${ri}`);
  };
  const move = (c: number, r: number, at: "start" | "end" = "end") => {
    if (r < 0 || c < 0 || c >= row.columns.length) return;
    if (r >= rowsShown) update(row.columns.map(col => ({ ...col, values: Array.from({ length: r + 1 }, (_, i) => col.values[i] ?? "") })));
    requestAnimationFrame(() => focusMathCell(table.current?.querySelector<HTMLElement>(`[data-cell="${c}:${r}"]`), at));
  };
  const cellMove = (ci: number, ri: number, to: CellMove): boolean => {
    const width = row.columns.length;
    switch (to) {
      case "enter": case "down": move(ci, ri + 1); return true;
      case "enter-up": case "up": move(ci, ri - 1); return true;
      case "left": if (ci > 0) move(ci - 1, ri); return true;
      case "right": if (ci < width - 1) move(ci + 1, ri, "start"); return true;
      case "previous":
        // Shift+Tab from the first cell of the first row leaves the table.
        if (ci > 0) move(ci - 1, ri);
        else if (ri > 0) move(width - 1, ri - 1);
        else return false;
        return true;
      case "next":
        if (ci < width - 1) move(ci + 1, ri);
        // Tab leaves the final cell instead of growing a row the user never meant to add.
        else if (ri + 1 < rowsShown) move(0, ri + 1);
        else return false;
        return true;
    }
  };
  const paste = (ci: number, ri: number, text: string) => {
    try { update(pasteTable(row, ci, ri, text, useGraph.getState().rows)); setPasteError(null); }
    catch (error) { setPasteError(error instanceof Error ? error.message : String(error)); }
    return true;
  };
  const removeColumn = (id: string) => update(row.columns.filter((c) => c.id !== id));
  // A regression is written by hand: `y_1 ~` goes in below the table, ready for any model.
  const fitColumn = isIdentifier(row.columns[0]?.latex ?? "") ? row.columns.slice(1).find((c) => isIdentifier(c.latex)) : undefined;
  const addRegression = () => {
    if (!fitColumn) return;
    const s = useGraph.getState();
    s.insertRow(expression(`${fitColumn.latex}\\sim `, fitColumn.color, { folder: row.folder }), row.id);
  };
  return (
    <div className="py-1.5">
      <div className="flex items-start gap-1">
      <div className="paper-scroll max-h-[420px] min-w-0 overflow-auto rounded-[5px] border border-rule">
        <table ref={table} className="border-collapse text-[17px]">
          <caption className="sr-only">Data table. Paste spreadsheet cells; use Tab, Enter, or arrow keys to navigate.</caption>
          <thead>
            <tr className="bg-chrome">
              <th className="border-b border-rule" aria-label="Row number" />
              {row.columns.map((c, ci) => (
                <th key={c.id} className="group/col relative min-w-[84px] border-b border-rule px-1.5 py-0.5 text-left font-normal [&:not(:first-child)]:border-l [&:not(:first-child)]:border-rule">
                  <div className="flex items-center gap-1.5">
                    {ci > 0 && (
                      <button aria-label={c.hidden ? "Show points" : "Hide points"} title={c.hidden ? "Show points" : "Hide points"}
                        className="h-2.5 w-2.5 shrink-0 rounded-full"
                        style={{ background: c.hidden ? "transparent" : css(c.color), boxShadow: `inset 0 0 0 1.5px ${css(c.color)}` }}
                        onClick={() => update(row.columns.map((x) => (x.id === c.id ? { ...x, hidden: !x.hidden } : x)))} />
                    )}
                    <div className="min-w-[40px] flex-1">
                      <MathInputCompact value={c.latex} onChange={(latex) => update(row.columns.map((x) => (x.id === c.id ? { ...x, latex } : x)), `head:${c.id}`)} />
                    </div>
                    {ci > 0 && row.columns.length > 2 && (
                      <button aria-label="Remove column" title="Remove column" onClick={() => removeColumn(c.id)}
                        className="table-remove-column grid h-5 w-5 place-items-center rounded text-muted opacity-0 hover:bg-hover hover:text-text group-hover/col:opacity-100">
                        <Icon name="close" className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {Array.from({ length: rowsShown }, (_, ri) => (
              <tr key={ri} className="group/cellrow [&:not(:last-child)]:border-b [&:not(:last-child)]:border-rule-2">
                <td className="relative bg-chrome px-1.5 text-center text-[11px] text-muted"><span>{ri + 1}</span>
                  <button aria-label={`Delete data row ${ri + 1}`} title="Delete data row" className="table-remove-row absolute inset-0 bg-chrome opacity-0 hover:text-accent group-hover/cellrow:opacity-100 focus-visible:opacity-100"
                    onClick={() => update(row.columns.map(col => ({ ...col, values: col.values.filter((_, i) => i !== ri) })))}>×</button>
                </td>
                {row.columns.map((c, ci) => (
                  <td key={c.id} className="p-0 [&:not(:first-child)]:border-l [&:not(:first-child)]:border-rule-2">
                    {/* The cell fills its column, so a wide header leaves no bare strip beside it. */}
                    <MathCell cell={`${ci}:${ri}`} value={c.values[ri] ?? ""} label={`Row ${ri + 1}, ${c.latex}`}
                      onChange={(latex) => setCell(ci, ri, latex)} onMove={(to) => cellMove(ci, ri, to)} onPaste={(text) => paste(ci, ri, text)}
                      className="table-cell-math w-full min-w-[84px] bg-graph px-1 focus-within:bg-[color-mix(in_srgb,var(--highlight)_7%,var(--graph))]" />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <Tip label="Add column">
        <IconButton label="Add column" className="h-7 w-7" onClick={() => {
          update([...row.columns, nextTableColumn(row.columns, useGraph.getState().rows)]);
        }}><Icon name="plus" className="h-4 w-4" /></IconButton>
      </Tip>
      </div>
      {pasteError && <div role="alert" className="mt-1 text-[13px] text-accent">{pasteError}</div>}
      <div className="mt-1 flex flex-wrap items-center gap-3 text-[13px] text-muted">
        {fitColumn && (
          <button aria-label="Add regression" title={`Adds ${fitColumn.latex} ~ below the table; type the model after it`}
            className="rounded px-1 hover:bg-hover hover:text-text" onClick={addRegression}>Add regression</button>
        )}
        <Check checked={!!row.drag} onChange={(drag) => useGraph.getState().updateRow(row.id, { drag })}>Drag points</Check>
        <Check checked={!row.hidden} onChange={(shown) => useGraph.getState().updateRow(row.id, { hidden: !shown })}>Plot table</Check>
      </div>
    </div>
  );
}

const small = "rounded px-1 text-[13px] hover:bg-hover hover:text-text disabled:opacity-40 disabled:hover:bg-transparent";

/** A variable name set like math: italic base with a real subscript, Greek upright. */
function Var({ name }: { name: string }) {
  const { base, sub, greek } = variable(name);
  return <>{greek ? base : <i>{base}</i>}{sub && <sub>{sub}</sub>}</>;
}

function RegressionFit({ fit }: { fit: ReturnType<typeof formatRegression> }) {
  return (
    <div>
      {fit.params.map((p, i) => <span key={i}><Var name={p.name} /> = {p.value},{"  "}</span>)}
      {fit.fit.label} = {fit.fit.value}
    </div>
  );
}

/** Results and controls under a `~` row: model, statistics, residuals, log mode and exports. */
function RegressionPanel({ row, fit }: { row: ExpressionRow; fit?: Regression }) {
  const settings = useGraph((s) => s.settings);
  const rows = useGraph((s) => s.rows);
  const meta = row.regression;
  const templated = followsTemplate(row);
  const residual = meta?.residualVariable ?? fit?.residual_variable;
  const input = meta?.x ?? fit?.input_variable ?? undefined;
  const plotted = !!meta?.residualsRow && rows.some((r) => r.id === meta.residualsRow);
  const table = meta?.x === undefined ? undefined : rows.find((r): r is TableRow => r.kind === "table" && r.columns[0]?.latex === meta.x);
  const columns = table?.columns.slice(1).filter((c) => isIdentifier(c.latex)) ?? [];
  const patch = (regression: NonNullable<ExpressionRow["regression"]>, latex = row.latex) =>
    useGraph.getState().updateRow(row.id, { latex, regression });

  const choose = (patchOf: { template?: FitModel; y?: string }) => {
    if (!meta || meta.x === undefined || meta.y === undefined || meta.index === undefined) return;
    const template = patchOf.template ?? (isFitModel(meta.template) ? meta.template : "Linear");
    const y = patchOf.y ?? meta.y;
    patch({ ...meta, template, y }, regressionLatex(meta.x, y, template, meta.index));
  };
  const togglePlot = (on: boolean) => {
    const s = useGraph.getState();
    if (!on) { if (meta?.residualsRow) s.removeRows([meta.residualsRow]); return; }
    if (!input || !residual) return;
    const points = expression(`\\left(${residualLatex(input)},${residualLatex(residual)}\\right)`, row.color, { folder: row.folder });
    s.commit((st) => {
      const next = [...st.rows];
      next.splice(next.findIndex((r) => r.id === row.id) + 1, 0, points);
      return { rows: next.map((r) => r.id === row.id && r.kind === "expression" ? { ...r, regression: { ...r.regression, residualVariable: residual, residualsRow: points.id } } : r) };
    });
  };

  const plain = { ...settings, fractions: false };
  return (
    <div className="mb-1 ml-0.5 space-y-1 text-[14px] text-muted" aria-label={fit ? "Regression results" : "Regression controls"}>
      {meta?.y !== undefined && (
        <div className="flex flex-wrap items-center gap-1.5">
          <Menu>
            <MenuTrigger asChild><button aria-label="Regression model" className={cn(small, "border border-rule")}>{templated ? `${meta.template} regression` : "Custom regression"} ▾</button></MenuTrigger>
            <MenuContent align="start">{FIT_MODELS.map((model) => <MenuItem key={model} onSelect={() => choose({ template: model })}>{model}</MenuItem>)}</MenuContent>
          </Menu>
          {columns.length > 1 && (
            <Menu>
              <MenuTrigger asChild><button aria-label="Regression column" className={cn(small, "border border-rule")}>{meta.y} ▾</button></MenuTrigger>
              <MenuContent align="start">{columns.map((c) => <MenuItem key={c.id} onSelect={() => choose({ y: c.latex })}>{c.latex}</MenuItem>)}</MenuContent>
            </Menu>
          )}
        </div>
      )}
      {fit && <>
        <RegressionFit fit={formatRegression(fit, settings)} />
        <div className="text-[13px]">RMSE = {num(fit.rmse, plain)}, {fit.sample_count} observations{fit.is_linear ? ", exact solution" : ""}</div>
        {!fit.converged && <div className="text-[13px] italic text-accent">Fit did not converge. Try a different model, or restrict the parameters, e.g. {"{1<b<5}"}.</div>}
      </>}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[13px]">
        {fit && residual && <span>Residuals <Var name={residual} /></span>}
        {fit && residual && input && <Check checked={plotted} onChange={togglePlot}>Plot</Check>}
        <Check checked={!!meta?.logMode} onChange={(logMode) => patch({ ...meta, logMode })}>Log mode</Check>
      </div>
      {fit && <div className="flex flex-wrap gap-x-2">
        <button className={small} disabled={!fit.export_source} title="Insert the fitted model as y = …"
          onClick={() => { if (fit?.export_source) useGraph.getState().insertRow(expression(`y=${fit.export_source}`, row.color, { folder: row.folder }), row.id); }}>Export to expression list</button>
        {templated && meta && <button className={small} title="Detach from the template so the model can be edited freely"
          onClick={() => patch({ ...meta, template: undefined })}>Export as custom regression</button>}
      </div>}
    </div>
  );
}

function MathInputCompact({ value, onChange }: { value: string; onChange: (v: string) => void }): ReactNode {
  return <div className="math-compact"><MathInput value={value} onChange={onChange} /></div>;
}
