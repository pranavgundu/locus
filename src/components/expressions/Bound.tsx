import { useState } from "react";
import { cn } from "../ui";

export function BoundInput({ value, editValue = value, onCommit, label, align, placeholder }: { value: string; editValue?: string; onCommit: (v: string) => void; label: string; align?: "right"; placeholder?: string }) {
  const [editing, setEditing] = useState<string | null>(null);
  if (editing === null) return <button aria-label={label} className="rounded px-1 italic hover:bg-hover hover:text-text" onClick={() => setEditing(editValue)}>{value || placeholder}</button>;
  return (
    <input autoFocus aria-label={label} placeholder={placeholder} value={editing} onFocus={(e) => e.target.select()} onChange={(e) => setEditing(e.target.value)}
      onBlur={() => { if (editing !== editValue) onCommit(editing); setEditing(null); }}
      onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); if (e.key === "Escape") setEditing(null); }}
      className={cn("w-16 rounded border border-rule bg-graph px-1 text-[13px] outline-none", align === "right" && "text-right")} />
  );
}
