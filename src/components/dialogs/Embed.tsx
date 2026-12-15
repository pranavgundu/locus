import { useEffect, useState } from "react";
import { useGraph } from "../../state/store";
import { embedSnippet, embedUrl, shareFragment } from "../../io/share";
import { Check, Dialog, DialogClose, DialogContent } from "../ui";

const clamp = (v: number) => Math.max(200, Math.min(2000, Math.round(v) || 200));

/** The HTML that shows the current graph on another website, as an iframe. */
export function EmbedDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const title = useGraph((s) => s.title);
  const [list, setList] = useState(false);
  const [width, setWidth] = useState(640);
  const [height, setHeight] = useState(420);
  const [fragment, setFragment] = useState<string | null>(null);
  const [omitted, setOmitted] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState<"copied" | "error" | null>(null);

  // The graph is captured when the dialog opens.
  useEffect(() => {
    if (!open) return;
    let live = true;
    setFragment(null); setError(null); setOmitted(0); setCopied(null);
    void shareFragment().then((made) => {
      if (!live) return;
      if ("error" in made) setError(made.error); else { setFragment(made.fragment); setOmitted(made.omitted ?? 0); }
    });
    return () => { live = false; };
  }, [open]);

  const code = fragment ? embedSnippet({ url: embedUrl(fragment, { list }), title, width, height }) : "";
  const copy = async () => {
    try { await navigator.clipboard.writeText(code); setCopied("copied"); } catch { setCopied("error"); }
    setTimeout(() => setCopied(null), 2500);
  };
  const number = (label: string, value: number, set: (v: number) => void) => (
    <label className="flex items-center gap-2">{label}
      <input type="number" min={200} max={2000} value={value} onChange={(e) => set(Number(e.target.value))} onBlur={() => set(clamp(value))} aria-label={label}
        className="w-[78px] rounded border border-rule bg-graph px-2 py-0.5 outline-none focus:border-text" />
    </label>
  );
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Embed on a website" description="Paste this into a page's HTML to show this graph there. Visitors can pan and zoom it, and a link opens it in Locus.">
        {error ? <p className="text-[14px] italic text-accent">{error}</p> : <>
          <div className="mb-3 flex flex-wrap items-center gap-x-5 gap-y-2 text-[14px]">
            {number("Width", width, setWidth)}
            {number("Height", height, setHeight)}
            <Check checked={list} onChange={setList}>Show the expression list</Check>
          </div>
          <textarea readOnly value={code} rows={5} aria-label="Embed code" onFocus={(e) => e.currentTarget.select()}
            className="w-full resize-y rounded border border-rule bg-graph p-2 font-mono text-[12px] outline-none focus:border-text" />
          {omitted > 0 && <p className="mt-2 text-[13px] italic text-accent">Pictures from the web are left out of embeds.</p>}
          <p className="mt-2 text-[13px] italic text-muted">The graph is stored in the link itself, as it is now. To show a later version, copy the code again.</p>
        </>}
        <div className="mt-3 flex items-center justify-end gap-2">
          {copied && <span role="status" className="mr-auto text-[13px] italic text-muted">{copied === "copied" ? "Embed code copied" : "Could not copy the code"}</span>}
          <DialogClose className="rounded border border-rule px-3 py-1 hover:bg-hover">Close</DialogClose>
          <button disabled={!code} onClick={() => { void copy(); }} className="rounded bg-text px-3 py-1 text-paper disabled:opacity-40">Copy code</button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
