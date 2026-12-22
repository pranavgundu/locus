import { useEffect, useState } from "react";
import { Dialog, DialogContent } from "../ui";
import { registerCommand } from "../../lib/shortcuts";
import { graphName } from "../../state/store";
import { renderStatic } from "../../mathfield";
import { listVersions, restoreVersion, saveVersion, type VersionMeta } from "../../io/versions";

const day = (at: number) => {
  const d = new Date(at), today = new Date();
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((start(today) - start(d)) / 86_400_000);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  return d.toLocaleDateString(undefined, { weekday: days < 7 ? "long" : undefined, day: "numeric", month: "long", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
};
const time = (at: number) => new Date(at).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });

/** Saved versions of every graph, newest first; any of them can replace the current graph. */
export function VersionHistoryDialog() {
  const [open, setOpen] = useState(false);
  const [versions, setVersions] = useState<VersionMeta[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => registerCommand("history", () => setOpen((o) => !o)), []);
  useEffect(() => {
    if (!open) return;
    let live = true;
    setVersions(null); setError(null);
    // The graph as it is now is a version too, so it is in the list and survives a restore.
    void saveVersion().then(listVersions).then((v) => { if (live) setVersions(v); },
      (e) => { if (live) setError(e instanceof Error ? e.message : String(e)); });
    return () => { live = false; };
  }, [open]);
  const restore = async (id: number) => {
    const failure = await restoreVersion(id).catch((e) => (e instanceof Error ? e.message : String(e)));
    if (failure) setError(failure);
    else setOpen(false);
  };
  const groups: [string, VersionMeta[]][] = [];
  for (const v of versions ?? []) {
    const label = day(v.at), last = groups[groups.length - 1];
    if (last?.[0] === label) last[1].push(v); else groups.push([label, [v]]);
  }
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent title="Version history" close description="Kept in this browser, from every tab. Restoring saves the current graph first, and Undo brings it back."
        className="[--dialog-top:8dvh] w-[min(620px,calc(100vw-32px))]">
        {error && <div role="alert" className="mb-2 text-[0.875rem] italic text-accent">{error}</div>}
        {!versions && !error && <div className="text-[0.875rem] italic text-muted">Loading…</div>}
        {versions?.length === 0 && <div className="text-[0.875rem] italic text-muted">No versions yet. One is saved every few minutes while you edit, and before a graph is cleared or replaced.</div>}
        <div className="max-h-[66vh] overflow-y-auto pr-1" data-versions>
          {groups.map(([label, list]) => (
            <section key={label} className="mb-3">
              <h3 className="mb-1 text-[0.8125rem] uppercase tracking-wide text-muted">{label}</h3>
              <ul>
                {list.map((v) => (
                  <li key={v.id} className="flex items-center gap-3 border-b border-rule-2 py-2" data-version={v.id}>
                    <div className="w-[64px] shrink-0 text-[0.8125rem] tabular-nums text-muted">{time(v.at)}</div>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[0.9375rem]">{graphName(v.title)} <span className="text-[0.8125rem] italic text-muted">· {v.rows} {v.rows === 1 ? "row" : "rows"}</span></div>
                      <div className="flex min-w-0 gap-4 overflow-hidden whitespace-nowrap text-[0.875rem] text-muted">
                        {v.preview.map((p, i) => "math" in p
                          ? <span key={i} className="mf-content shrink-0" dangerouslySetInnerHTML={{ __html: renderStatic(p.math) }} />
                          : <span key={i} className="shrink-0 truncate italic">{p.text}</span>)}
                      </div>
                    </div>
                    <button onClick={() => { void restore(v.id); }} aria-label={`Restore ${graphName(v.title)} from ${day(v.at).toLowerCase()} at ${time(v.at)}`}
                      className="shrink-0 rounded border border-rule px-2.5 py-0.5 text-[0.875rem] text-muted hover:bg-hover hover:text-text">Restore</button>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      </DialogContent>
    </Dialog>
  );
}
