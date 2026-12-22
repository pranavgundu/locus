import { useState } from "react";
import { useGraph } from "../../state/store";
import { tableFromFunction } from "../../engine/sample";
import { evaluateNumericInput } from "../../engine/numbers";
import { sliderParts } from "../../graph/points";
import { functionHead, tableFromValue } from "../../lib/table";
import type { Value } from "../../lib/types";
import type { ExpressionRow } from "../../state/model";

const button = "rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text";
const field = "w-16 rounded border border-rule bg-graph px-1 py-px text-text";

/** "Make table" under a function, a point or a list: sample it into a new x/y table, in one undo step. */
export function TableMaker({ row, value }: { row: ExpressionRow; value: Value | null | undefined }) {
  const head = functionHead(row.latex);
  const fixed = head ? null : tableFromValue(value, useGraph.getState().rows);
  const [open, setOpen] = useState(false);
  const [range, setRange] = useState<{ from: string; to: string; count: string } | null>(null);
  // An error belongs to the row text it was made from: editing the row clears it.
  const [failed, setFailed] = useState<{ latex: string; message: string } | null>(null);
  const error = failed?.latex === row.latex ? failed.message : null;
  if (!head && !fixed) return null;
  const insert = (table: NonNullable<typeof fixed>) => useGraph.getState().insertRow({ ...table, folder: row.folder }, row.id);
  const show = () => {
    // Start from the visible x range, as a spreadsheet would from the graph's own window.
    const { xMin, xMax } = useGraph.getState().view;
    setRange({ from: String(Math.round(xMin)), to: String(Math.round(xMax)), count: "11" });
    setOpen(true);
  };
  const create = async () => {
    const s = useGraph.getState();
    try {
      // As in slider bounds: `pi`, `2a` and other expressions count.
      const scope = Object.fromEntries(s.rows.flatMap((r) => {
        const parts = r.kind === "expression" ? sliderParts(r.latex, s.settings.decimalComma) : null;
        return parts ? [[parts.name, parts.value]] : [];
      }));
      const num = async (text: string) => (text.trim() ? await evaluateNumericInput(text, s.settings, scope) : null) ?? NaN;
      const [from, to, count] = await Promise.all([range!.from, range!.to, range!.count].map(num));
      insert(await tableFromFunction(row.latex, s.rows, s.settings, from, to, count));
      setOpen(false); setFailed(null);
    } catch (e) { setFailed({ latex: row.latex, message: e instanceof Error ? e.message : String(e) }); }
  };
  return (
    <div className="-mt-0.5 mb-1 ml-0.5 flex flex-wrap items-center gap-1.5 text-[0.8125rem] text-muted">
      {!open && <button className={button} aria-label="Make table" onClick={() => head ? show() : insert(tableFromValue(value, useGraph.getState().rows)!)}>Make table</button>}
      {open && range && (
        <form className="flex flex-wrap items-center gap-1.5" onSubmit={(e) => { e.preventDefault(); void create(); }}>
          {(["from", "to", "count"] as const).map(key => (
            <label key={key} className="flex items-center gap-1 italic">{key}
              <input className={field} inputMode={key === "count" ? "numeric" : "text"} aria-label={`Table ${key}`} value={range[key]} onChange={(e) => setRange({ ...range, [key]: e.target.value })} />
            </label>
          ))}
          <button type="submit" className={button}>Create</button>
          <button type="button" className={button} onClick={() => { setOpen(false); setFailed(null); }}>Cancel</button>
        </form>
      )}
      {error && <span role="alert" className="italic text-accent">{error}</span>}
    </div>
  );
}
