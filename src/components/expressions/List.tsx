import { useShallow } from "zustand/react/shallow";
import { useCallback, useEffect, useRef, useState } from "react";
import { useGraph, visibleRows } from "../../state/store";
import { subtreeIds } from "../../state/model";
import { registerCommand } from "../../lib/shortcuts";
import { currentRowId } from "../../lib/commands";
import { TickerBar } from "./Ticker";
import { postNotice } from "../../lib/notice";
import { importDataFile, isDataFile } from "../../io/tabular";
import { AddRow } from "./Add";
import { RowView } from "./Row";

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
    <div ref={list} className="expression-scroll paper-scroll flex min-h-0 flex-1 flex-col overflow-y-auto pb-16" onPointerDown={(e) => { if (e.target === e.currentTarget) useGraph.getState().clearSelection(); }}
      onDragOver={(e) => { if (e.dataTransfer.types.includes("Files")) e.preventDefault(); }}
      onDrop={(e) => {
        if (!e.dataTransfer.types.includes("Files")) return;
        // Always handled: a dropped file the browser would open replaces the app with it.
        e.preventDefault();
        const file = [...e.dataTransfer.files].find(isDataFile);
        if (file) void importDataFile(file);
        else postNotice("Drop a .csv or .tsv file to import it as a table. Use the folder button to open a graph.");
      }}>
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
