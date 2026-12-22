import { useEffect, useRef, useState } from "react";
import { cn } from "../ui";

export function BoundInput({ value, editValue = value, onCommit, label, align, placeholder }: { value: string; editValue?: string; onCommit: (v: string) => void; label: string; align?: "right"; placeholder?: string }) {
  const [editing, setEditing] = useState<string | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  /** The keyboard ended the edit, so it stays on the number instead of falling to the page. */
  const back = useRef(false);
  useEffect(() => { if (editing === null && back.current) { back.current = false; button.current?.focus(); } }, [editing]);
  const finish = (commit: boolean) => {
    if (commit && editing !== null && editing !== editValue) onCommit(editing);
    setEditing(null);
  };
  if (editing === null) return (
    <button ref={button} type="button" aria-label={`${label}: ${value || placeholder || "blank"}`} onClick={() => setEditing(editValue)}
      className={cn("rounded px-1 italic hover:bg-hover hover:text-text pointer-coarse:min-h-8 pointer-coarse:min-w-10", align === "right" ? "text-right" : "text-left")}>{value || placeholder}</button>
  );
  return (
    <input autoFocus aria-label={label} placeholder={placeholder} value={editing} onFocus={(e) => e.target.select()} onChange={(e) => setEditing(e.target.value)}
      onBlur={() => { if (!back.current) finish(true); }}
      onKeyDown={(e) => {
        if (e.key !== "Enter" && e.key !== "Escape") return;
        // Otherwise this same Enter presses the button that takes the focus.
        e.preventDefault();
        back.current = true;
        finish(e.key === "Enter");
      }}
      className={cn("w-16 rounded border border-rule bg-graph px-1 text-[0.8125rem] outline-none focus:border-text", align === "right" && "text-right")} />
  );
}
