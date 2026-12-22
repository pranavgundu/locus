import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { cn, Icon, IconButton } from "../ui";
import { useGraph } from "../../state/store";
import { expression, nextInk, type FolderRow } from "../../state/model";
import { ShowWhenField } from "../Condition";
import { leaveRow, removeEmptyRow } from "./navigation";

export function FolderBody({ row }: { row: FolderRow }) {
  const ref = useRef<HTMLInputElement>(null);
  // The show-when field stays open while the folder has a condition.
  const [conditionOpen, setConditionOpen] = useState(false);
  const showCondition = conditionOpen || !!row.showWhen;
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => {
    const el = ref.current;
    if (!focus || !el) return;
    el.focus({ preventScroll: true });
    // A new folder's title is there to be replaced; one with a name of its own only gets the caret.
    if (el.value === "Folder") el.select();
    else { const at = focus.atEnd ? el.value.length : 0; el.setSelectionRange(at, at); }
  }, [focus]);
  // Enter starts the folder's first expression, opening it if collapsed. Its default is
  // prevented, or it would carry on into the new expression and add another.
  const enter = () => {
    const s = useGraph.getState();
    if (row.collapsed) s.updateRow(row.id, { collapsed: false });
    s.insertRow(expression("", nextInk(s.rows)), row.id);
  };
  const keyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing || e.shiftKey || e.altKey || e.metaKey || e.ctrlKey) return;
    if (e.key === "Enter") { e.preventDefault(); enter(); }
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") { e.preventDefault(); leaveRow(row.id, e.key === "ArrowUp" ? -1 : 1); }
    // Only an empty folder goes with its last letter; one that holds rows would take them along.
    else if (e.key === "Backspace" && !e.repeat && !e.currentTarget.value && !useGraph.getState().rows.some((r) => r.folder === row.id)) { e.preventDefault(); removeEmptyRow(row.id); }
  };
  return (
    <>
    <div className="flex items-center gap-1">
      <input ref={ref} value={row.title} aria-label="Folder title" onKeyDown={keyDown}
        onChange={(e) => useGraph.getState().updateRow(row.id, { title: e.target.value }, `folder:${row.id}`)}
        className="min-w-0 flex-1 bg-transparent py-1.5 text-[1rem] italic text-muted outline-none focus:text-text" />
      <button aria-label="Show folder when" aria-expanded={showCondition} title="Show the folder only while a condition is true"
        onClick={() => { if (showCondition && !row.showWhen) setConditionOpen(false); else setConditionOpen(true); }}
        className={cn("h-7 rounded px-1.5 text-[0.8125rem] italic hover:bg-hover", showCondition ? "text-text" : "text-muted")}>if</button>
      <IconButton label={row.hidden ? "Show folder" : "Hide folder"} className="h-7 w-7" onClick={() => useGraph.getState().updateRow(row.id, { hidden: !row.hidden })}>
        <Icon name={row.hidden ? "eyeOff" : "eye"} className="h-4 w-4" />
      </IconButton>
    </div>
    {showCondition && <div className="flex items-start gap-2 pb-1 pr-8 text-[0.8125rem]">
      <span className="pt-0.5 italic text-muted">show when</span>
      <ShowWhenField row={row} className="min-w-0 flex-1" autoFocus={conditionOpen && !row.showWhen} />
    </div>}
    </>
  );
}
