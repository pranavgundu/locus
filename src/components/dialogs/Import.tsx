import { useRef, useState } from "react";
import { useGraph } from "../../state/store";
import { readDesmos } from "../../io/desmos";
import { postNotice } from "../../lib/notice";
import { Dialog, DialogClose, DialogContent } from "../ui";

export function ImportDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const attemptId = useRef(0);
  const controller = useRef<AbortController | null>(null);
  const run = async () => {
    // Every attempt owns an abort controller and an id; a cancel or a newer import retires the older one.
    controller.current?.abort();
    const c = new AbortController();
    const id = attemptId.current + 1;
    attemptId.current = id;
    controller.current = c;
    setBusy(true);
    setError(null);
    try {
      const doc = await readDesmos(text, c.signal);
      if (attemptId.current !== id) return; // canceled, or superseded by a newer import
      useGraph.getState().load(doc);
      if (doc.skipped.length) postNotice(`Imported from Desmos. Left out: ${doc.skipped.join(", ")}.`);
      onOpenChange(false);
      setText("");
    } catch (e) {
      if (attemptId.current !== id) return;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (attemptId.current === id) setBusy(false);
    }
  };
  const cancel = () => {
    attemptId.current++;
    controller.current?.abort();
    controller.current = null;
    setBusy(false);
    setError(null);
    onOpenChange(false);
  };
  return (
    <Dialog open={open} onOpenChange={(o) => { if (o) onOpenChange(o); else cancel(); }}>
      <DialogContent title="Import from Desmos" description="Paste a link to a Desmos graph (graphing calculator, 3D or Geometry), or the JSON from Calc.getState(). This replaces the current graph; Undo brings it back.">
        <textarea autoFocus value={text} onChange={(e) => setText(e.target.value)} rows={6} placeholder={"https://www.desmos.com/calculator/…\nhttps://www.desmos.com/3d/…\nhttps://www.desmos.com/geometry/…"}
          className="w-full resize-y rounded border border-rule bg-graph p-2 font-mono text-[0.8125rem] outline-none focus:border-text" />
        {error && <p role="alert" className="mt-2 text-[0.875rem] italic text-accent">{error}</p>}
        <div className="mt-3 flex justify-end gap-2">
          <DialogClose className="rounded border border-rule px-3 py-1 hover:bg-hover">Cancel</DialogClose>
          <button disabled={!text.trim() || busy} onClick={run} className="rounded bg-text px-3 py-1 text-paper disabled:opacity-40">{busy ? "Importing…" : "Import"}</button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
