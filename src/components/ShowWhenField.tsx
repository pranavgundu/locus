import { humanizeError } from "../lib/humanize-error";
import type { Row } from "../state/model";
import { useGraph } from "../state/store";
import { useScene } from "../engine/scene";
import { conditionHolds, conditionId } from "../engine/document";
import { cn } from "./ui";

/**
 * A row's or folder's show-when condition: while it is false the row (or everything in the
 * folder) draws nothing. Sliders and actions that change its variables show and hide it.
 */
export function ShowWhenField({ row, className, autoFocus }: { row: Row; className?: string; autoFocus?: boolean }) {
  const scene = useScene((s) => s.result?.rows.get(conditionId(row.id)));
  const text = row.showWhen ?? "";
  const error = text.trim() && scene?.error ? humanizeError(scene.error) : null;
  const off = !!text.trim() && !!scene && !conditionHolds(scene);
  return (
    <div className={className}>
      <input value={text} placeholder="a > 2" aria-label={`Show ${row.kind === "folder" ? "folder" : "row"} when`} spellCheck={false} autoFocus={autoFocus}
        aria-invalid={!!error}
        onChange={(e) => useGraph.getState().updateRow(row.id, { showWhen: e.target.value || undefined }, `when:${row.id}`)}
        className={cn("w-full rounded border border-rule bg-graph px-1.5 py-0.5 outline-none placeholder:text-muted/60 focus:border-text aria-invalid:border-accent")} />
      {error ? <div role="alert" className="mt-1 text-[12px] italic text-accent">{error}</div>
        : off ? <div className="mt-1 text-[12px] italic text-muted" data-show-when="hidden">False now, so hidden.</div> : null}
    </div>
  );
}
