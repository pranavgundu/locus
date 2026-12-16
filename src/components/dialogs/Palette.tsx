import { useEffect, useMemo, useRef, useState } from "react";
import { Dialog, DialogContent, cn } from "../ui";
import { registerCommand } from "../../lib/shortcuts";
import { functionCatalog, insertionSteps, loadCatalog, onCatalog, searchFunctions, type FunctionInfo } from "../../lib/catalog";
import { fields } from "../fields";
import { useGraph, visibleRows } from "../../state/store";
import { expression, fieldRowId, nextInk } from "../../state/model";
import type { MathInputHandle } from "../Input";

/** The expression editor a function should go into: the one being edited, else the selected row, else a new row. */
function destination(): Promise<MathInputHandle | undefined> {
  const s = useGraph.getState();
  const id = s.active ? fieldRowId(s.active) : s.selection.at(-1);
  const current = id ? fields.get(id) : undefined;
  if (current) return Promise.resolve(current);
  const last = [...visibleRows(s.rows)].reverse().find((r) => r.kind === "expression" && !r.matrix && fields.has(r.id));
  if (last && last.kind === "expression" && !last.latex.trim()) return Promise.resolve(fields.get(last.id));
  const row = expression("", nextInk(s.rows));
  s.insertRow(row, last?.id ?? null);
  return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve(fields.get(row.id)))));
}

/** Put a function into an editor: its name, `(`, and empty slots for the other arguments. */
export async function insertFunction(info: FunctionInfo, target?: MathInputHandle) {
  const handle = target ?? await destination();
  if (!handle) return;
  const steps = insertionSteps(info);
  steps.forEach((step, i) => handle.perform(step === "left" ? "left" : step, i === steps.length - 1));
}

/** Cmd/Ctrl+K: every function the engine has, searchable by name or by what it does. */
export function PaletteDialog() {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [, refresh] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const target = useRef<MathInputHandle | undefined>(undefined);
  useEffect(() => registerCommand("palette", () => setOpen((o) => !o)), []);
  useEffect(() => onCatalog(() => refresh((n) => n + 1)), []);
  useEffect(() => {
    if (!open) return;
    setQuery(""); setIndex(0);
    const s = useGraph.getState();
    const id = s.active ? fieldRowId(s.active) : undefined;
    target.current = id ? fields.get(id) : undefined;
    void loadCatalog().catch(() => {});
  }, [open]);
  const results = useMemo(() => searchFunctions(query), [query, functionCatalog()]);
  useEffect(() => { list.current?.children[index]?.scrollIntoView({ block: "nearest" }); }, [index]);
  const choose = (info: FunctionInfo | undefined) => {
    if (!info) return;
    const handle = target.current;
    setOpen(false);
    void insertFunction(info, handle);
  };
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent title="Functions" className="top-[10%] w-[min(600px,calc(100vw-32px))]">
        <input autoFocus value={query} placeholder="Search by name or what it does" aria-label="Search functions"
          role="combobox" aria-expanded aria-controls="palette-list" aria-activedescendant={results[index] ? `palette-${results[index].name}` : undefined}
          onChange={(e) => { setQuery(e.target.value); setIndex(0); }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") { e.preventDefault(); setIndex((i) => Math.min(results.length - 1, i + 1)); }
            else if (e.key === "ArrowUp") { e.preventDefault(); setIndex((i) => Math.max(0, i - 1)); }
            else if (e.key === "Enter") { e.preventDefault(); choose(results[index]); }
          }}
          className="w-full rounded border border-rule bg-paper px-2 py-1.5 text-[16px] outline-none focus:border-text" />
        <ul ref={list} id="palette-list" role="listbox" aria-label="Functions" className="mt-2 max-h-[52vh] overflow-y-auto">
          {results.map((info, i) => (
            <li key={info.name} id={`palette-${info.name}`} role="option" aria-selected={i === index} data-function={info.name}
              onMouseMove={() => setIndex(i)} onClick={() => choose(info)}
              className={cn("cursor-pointer rounded px-2 py-1", i === index && "bg-hover")}>
              <div className="font-mono text-[14px]">{info.signature}</div>
              <div className="text-[13px] text-muted">{info.description}</div>
            </li>
          ))}
          {!results.length && <li className="px-2 py-3 text-[14px] italic text-muted">{functionCatalog().length ? "No function matches." : "Loading…"}</li>}
        </ul>
      </DialogContent>
    </Dialog>
  );
}
