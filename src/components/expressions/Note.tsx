import { useEffect, useRef } from "react";
import { useGraph } from "../../state/store";
import { type NoteRow } from "../../state/model";

export function NoteBody({ row }: { row: NoteRow }) {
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
