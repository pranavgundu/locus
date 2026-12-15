import { humanizeError } from "../../lib/errors";
import { memo, useCallback, useRef, type CSSProperties } from "react";
import { StylePopover } from "../Style";
import { cn, Icon } from "../ui";
import { useGraph } from "../../state/store";
import { useScene } from "../../engine/scene";
import { css } from "../../graph/colors";
import { type Row } from "../../state/model";
import { ExpressionBody } from "./Expression";
import { NoteBody } from "./Note";
import { ImageBody } from "./Image";
import { FolderBody } from "./Folder";
import { TableBody } from "./Table";
import { Boundary, rowCrash } from "../Boundary";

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
export const RowView = memo(function RowView({ id, ...props }: RowProps) {
  const row = useGraph((s) => rowById(s.rows, id));
  if (!row) return null;
  // A row that throws while rendering shows a notice in its place; editing it tries again.
  return (
    <Boundary resetKey={row} fallback={rowCrash(row.id, row.kind === "expression" ? row.latex : "")}>
      <RowBody row={row} {...props} />
    </Boundary>
  );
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
