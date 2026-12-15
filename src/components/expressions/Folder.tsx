import { useEffect, useRef, useState } from "react";
import { cn, Icon, IconButton } from "../ui";
import { useGraph } from "../../state/store";
import { expression, nextInk, type FolderRow } from "../../state/model";
import { ShowWhenField } from "../Condition";

export function FolderBody({ row }: { row: FolderRow }) {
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
