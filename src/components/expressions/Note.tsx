import { useEffect, useRef, type KeyboardEvent } from "react";
import { useGraph } from "../../state/store";
import { type NoteRow } from "../../state/model";
import { leaveRow, removeEmptyRow } from "./navigation";

export function NoteBody({ row }: { row: NoteRow }) {
  const ref = useRef<HTMLTextAreaElement>(null);
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => {
    const el = ref.current;
    if (!focus || !el) return;
    el.focus({ preventScroll: true });
    const at = focus.atEnd ? el.value.length : 0;
    el.setSelectionRange(at, at);
  }, [focus]);
  // The arrows leave the note once they have no line left to move to, and Backspace deletes an empty one.
  const keyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing || e.shiftKey || e.altKey || e.metaKey || e.ctrlKey) return;
    const el = e.currentTarget;
    if (e.key === "Backspace" && !el.value && !e.repeat) { e.preventDefault(); return removeEmptyRow(row.id); }
    const dir = e.key === "ArrowUp" ? -1 : e.key === "ArrowDown" ? 1 : 0;
    if (!dir) return;
    const style = getComputedStyle(el), text = el.scrollHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
    if (text < 1.5 * parseFloat(style.lineHeight)) { e.preventDefault(); return leaveRow(row.id, dir); }
    // Wrapped lines are the browser's to know: a key that did not move the caret was on the last one.
    const { selectionStart, selectionEnd } = el;
    requestAnimationFrame(() => {
      if (document.activeElement === el && el.selectionStart === selectionStart && el.selectionEnd === selectionEnd) leaveRow(row.id, dir);
    });
  };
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
    <textarea ref={ref} rows={1} value={row.text} placeholder="Note" onKeyDown={keyDown}
      onChange={(e) => useGraph.getState().updateRow(row.id, { text: e.target.value }, `note:${row.id}`)}
      className="block w-full resize-none bg-transparent py-2 text-[0.9375rem] italic leading-snug text-muted outline-none placeholder:text-muted" />
  );
}
