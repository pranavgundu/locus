import { useShallow } from "zustand/react/shallow";
import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useGraph, visibleRows } from "../../state/store";
import { subtreeIds, type Row } from "../../state/model";
import { dropAt, type Drop } from "../../state/order";
import { registerCommand } from "../../lib/shortcuts";
import { currentRowId } from "../../lib/commands";
import { TickerBar } from "./Ticker";
import { fields } from "../fields";
import { cn } from "../ui";
import { AddRow } from "./Add";
import { RowView } from "./Row";
import { revealRow } from "./navigation";

/** The visible rows as strings, `number id` (`F id` for a folder), so the list compares them cheaply. Numbers
 *  count every row but folder headers, collapsed ones included, as equation numbers would. */
function numbered(rows: Row[]): string[] {
  const shown = new Set(visibleRows(rows).map((r) => r.id));
  let n = 0;
  return rows.flatMap((r) => {
    const number = r.kind === "folder" ? "F" : String(++n);
    return shown.has(r.id) ? [`${number} ${r.id}`] : [];
  });
}

/** A finger or pen rests this long on a row's number to pick the row up; moving sooner scrolls the list. */
const HOLD_MS = 250;
/** Dragging this close to the list's top or bottom scrolls it. */
const EDGE = 36;

type Drag = {
  ids: string[]; moving: Set<string>; pointerId: number; touch: boolean;
  /** Where the pointer went down and where it is. */
  from: { x: number; y: number }; at: { x: number; y: number };
  /** `waiting` for a finger to rest, `ready` to move, `moving`, or `cancelled` by Esc until the pointer is up. */
  phase: "waiting" | "ready" | "moving" | "cancelled";
  hold?: ReturnType<typeof setTimeout>; frame?: number;
};

export function ExpressionList() {
  // Shallow-equal across edits to row contents, so a slider tick does not re-render the list; each
  // row subscribes to its own row.
  const shown = useGraph(useShallow((s) => numbered(s.rows))).map((t) => { const [number, id] = t.split(" "); return { id, number: number === "F" ? "" : number }; });
  const [styleFor, setStyleFor] = useState<string | null>(null);
  const [drop, setDrop] = useState<Drop | null>(null);
  const [lifted, setLifted] = useState<Set<string> | null>(null);
  const list = useRef<HTMLDivElement>(null);
  // Drag to reorder from the number column.
  const dragging = useRef<Drag | null>(null);

  // Stable callbacks: rows are memoized, so a keystroke re-renders only the edited row.
  const beginDrag = useCallback((id: string, e: ReactPointerEvent) => {
    if (dragging.current) return;
    const { selection, rows } = useGraph.getState();
    const ids = selection.includes(id) ? selection : [id], touch = e.pointerType !== "mouse";
    const at = { x: e.clientX, y: e.clientY };
    const d: Drag = { ids, moving: subtreeIds(rows, ids), pointerId: e.pointerId, touch, from: at, at, phase: touch ? "waiting" : "ready" };
    if (touch) d.hold = setTimeout(() => { d.phase = "ready"; setLifted(d.moving); }, HOLD_MS);
    dragging.current = d;
  }, []);
  /** Whether the press just ending moved a row (or was cancelled doing so), and so is not a click. */
  const wasDrag = useCallback(() => dragging.current?.phase === "moving" || dragging.current?.phase === "cancelled", []);
  /** Once a finger holds a row, its moves are the drag's and not the browser's scrolling. The listener has to be
   *  there before the touch starts, and only on the numbers, so the rest of the list scrolls freely. */
  const holdTouch = useCallback((gutter: HTMLElement | null) => {
    if (!gutter) return;
    const keep = (e: Event) => { const d = dragging.current; if (d?.touch && d.phase !== "waiting") e.preventDefault(); };
    gutter.addEventListener("touchmove", keep, { passive: false });
    gutter.addEventListener("contextmenu", keep);
    return () => { gutter.removeEventListener("touchmove", keep); gutter.removeEventListener("contextmenu", keep); };
  }, []);
  const setStyleOpen = useCallback((id: string, open: boolean) => setStyleFor(open ? id : null), []);
  useEffect(() => registerCommand("style", () => {
    const id = currentRowId();
    if (id && useGraph.getState().rows.find((r) => r.id === id)?.kind === "expression") setStyleFor((open) => (open === id ? null : id));
  }), []);

  useEffect(() => {
    let target: Drop | null = null;
    const aim = (next: Drop | null) => {
      target = next;
      setDrop((old) => (old && next && old.before === next.before && old.folder === next.folder && old.mark?.id === next.mark?.id && old.mark?.edge === next.mark?.edge ? old : next));
    };
    /** The place under the pointer; outside the list there is none, and letting go there changes nothing. */
    const track = (d: Drag) => {
      const box = list.current!.getBoundingClientRect(), { x, y } = d.at;
      if (x < box.left || x > box.right || y < box.top || y > box.bottom) return aim(null);
      const rows = useGraph.getState().rows;
      const boxes = [...list.current!.querySelectorAll<HTMLElement>(":scope > [data-row]")].map((el) => ({ id: el.dataset.row!, r: el.getBoundingClientRect() }));
      const over = boxes.find(({ r }) => y < r.bottom);
      aim(over ? dropAt(rows, over.id, (y - over.r.top) / over.r.height, d.moving) : { before: null, mark: null });
    };
    const scroll = (d: Drag) => {
      const el = list.current!, box = el.getBoundingClientRect(), { x, y } = d.at;
      // Farther past the edge is faster.
      const past = x < box.left || x > box.right ? 0 : y < box.top + EDGE ? y - box.top - EDGE : y > box.bottom - EDGE ? y - box.bottom + EDGE : 0;
      const before = el.scrollTop;
      if (past) el.scrollTop += Math.sign(past) * Math.min(16, 2 + Math.abs(past) / 3);
      if (el.scrollTop !== before) track(d);
      d.frame = requestAnimationFrame(() => scroll(d));
    };
    const rest = (d: Drag) => {
      clearTimeout(d.hold);
      if (d.frame !== undefined) cancelAnimationFrame(d.frame);
      document.body.style.cursor = "";
      target = null;
      setDrop(null);
      setLifted(null);
    };
    const move = (e: PointerEvent) => {
      const d = dragging.current;
      if (!d || d.pointerId !== e.pointerId || d.phase === "cancelled") return;
      d.at = { x: e.clientX, y: e.clientY };
      if (d.phase === "waiting") {
        if (Math.hypot(d.at.x - d.from.x, d.at.y - d.from.y) > 8) { rest(d); dragging.current = null; }
        return;
      }
      if (d.phase === "ready") {
        if (Math.abs(d.at.y - d.from.y) < 5) return;
        d.phase = "moving";
        document.body.style.cursor = "grabbing";
        setLifted(d.moving);
        d.frame = requestAnimationFrame(() => scroll(d));
      }
      track(d);
    };
    const finish = (e: PointerEvent) => {
      const d = dragging.current;
      if (!d || d.pointerId !== e.pointerId) return;
      const place = e.type === "pointerup" && d.phase === "moving" ? target : null;
      dragging.current = null;
      rest(d);
      if (!place) return;
      useGraph.getState().moveRows(d.ids, place.before, place.folder);
      // The keyboard goes on from the row that moved.
      requestAnimationFrame(() => list.current?.querySelector<HTMLElement>(`[data-row="${CSS.escape(d.ids[0])}"] .expression-gutter`)?.focus({ preventScroll: true }));
    };
    const cancel = (e: KeyboardEvent) => {
      const d = dragging.current;
      if (e.key !== "Escape" || d?.phase !== "moving") return;
      d.phase = "cancelled";
      rest(d);
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", finish);
    addEventListener("pointercancel", finish);
    addEventListener("keydown", cancel, true);
    return () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", finish);
      removeEventListener("pointercancel", finish);
      removeEventListener("keydown", cancel, true);
      if (dragging.current) rest(dragging.current);
      dragging.current = null;
    };
  }, []);

  useEffect(() => {
    /** The caret is asked into a row before the row, or the dialog or menu that asked, has finished with the
     *  focus. Two frames on, a row that still has not got it (it has no editor, or a closing dialog gave the
     *  focus back to a button) gets it here; a field someone has moved to since keeps it. */
    const land = (focus: { id: string; atEnd: boolean }) => {
      if (useGraph.getState().focus !== focus) return;
      const row = list.current?.querySelector<HTMLElement>(`[data-row="${CSS.escape(focus.id)}"]`);
      const inside = () => row?.contains(document.activeElement);
      const active = document.activeElement;
      if (row && !inside() && (!active || active === document.body || (active.matches("button") && !active.closest("[role=dialog], [role=menu]")))) {
        fields.get(focus.id)?.focus(focus.atEnd);
        if (!inside()) row.querySelector<HTMLElement>(".expression-gutter")?.focus({ preventScroll: true });
      }
      revealRow(focus.id);
    };
    return useGraph.subscribe((s, p) => {
      const { focus, shown } = s;
      if (focus && focus !== p.focus) requestAnimationFrame(() => { revealRow(focus.id); requestAnimationFrame(() => land(focus)); });
      if (shown && shown !== p.shown) requestAnimationFrame(() => revealRow(shown.id));
    });
  }, []);

  return (
    <div ref={list} tabIndex={-1} className="expression-scroll paper-scroll flex min-h-0 flex-1 flex-col overflow-y-auto pb-16 outline-none" onPointerDown={(e) => { if (e.target === e.currentTarget) useGraph.getState().clearSelection(); }}>
      <TickerBar />
      {shown.map((row) => (
        <div key={row.id} data-row={row.id} className={cn("relative", lifted?.has(row.id) && "opacity-40")}
          // The folder a dragged row would join, collapsed or not.
          data-drop-folder={(drop && drop.folder === row.id) || undefined}
          style={drop && drop.folder === row.id ? { boxShadow: "inset 0 0 0 2px var(--accent)" } : undefined}>
          {drop?.mark?.id === row.id && <div data-drop-line className={cn("pointer-events-none absolute inset-x-0 z-10 h-[2px] bg-accent", drop.mark.edge === "top" ? "-top-px" : "-bottom-px")} />}
          <RowView id={row.id} number={row.number} styleOpen={styleFor === row.id} setStyleOpen={setStyleOpen}
            onGutterDown={beginDrag} wasDrag={wasDrag} holdTouch={holdTouch} />
        </div>
      ))}
      {drop && !drop.mark && <div data-drop-line className="h-[2px] shrink-0 bg-accent" />}
      <AddRow />
    </div>
  );
}
