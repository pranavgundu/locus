import { useEffect, useMemo, useRef, useState } from "react";
import { useGraph } from "../../state/store";
import { animatableSliders, defaultSeconds, MAX_FPS, MAX_FRAMES, MAX_SECONDS, MIN_FPS, planFrames } from "../../state/frames";
import { exportAnimation } from "../../graph/animate";
import { MAX_GIF_FPS } from "../../graph/gif";
import { webmSupported } from "../../graph/webm";
import { sliderParts } from "../../graph/points";
import { Check, Dialog, DialogClose, DialogContent, NumberInput, Segmented } from "../ui";

/** Export a slider's motion as a WebM video or a GIF. */
export function AnimateDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const rows = useGraph((s) => s.rows);
  const decimalComma = useGraph((s) => s.settings.decimalComma);
  const sliders = useMemo(() => animatableSliders(rows, decimalComma), [rows, decimalComma]);
  const [id, setId] = useState("");
  const [format, setFormat] = useState<"webm" | "gif">(webmSupported() ? "webm" : "gif");
  const [fps, setFps] = useState(30);
  const [seconds, setSeconds] = useState(6);
  const [width, setWidth] = useState(640);
  const [loop, setLoop] = useState(true);
  const [progress, setProgress] = useState<[number, number] | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const abort = useRef<AbortController | null>(null);
  const chosen = sliders.find((r) => r.id === id) ?? sliders[0];

  // Starting from the playing slider, and its own duration.
  useEffect(() => {
    if (!open) return;
    const first = sliders.find((r) => r.playing) ?? sliders[0];
    if (first) { setId(first.id); setSeconds(defaultSeconds(first)); }
    setMessage(null); setProgress(null);
  }, [open]);

  const run = async () => {
    if (!chosen) return;
    abort.current = new AbortController();
    setMessage(null); setProgress([0, 1]);
    try {
      const result = await exportAnimation({ id: chosen.id, fps, seconds, width, format, loop, signal: abort.current.signal, onProgress: (d, t) => setProgress([d, t]) });
      if (result) setMessage(result); else onOpenChange(false);
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    }
    setProgress(null);
  };
  const busy = progress !== null;
  // The limit on frames shortens a fast, long clip, and a GIF has a lower top speed: say what will come out.
  const plan = chosen ? planFrames(rows, chosen.id, format === "gif" ? Math.min(fps, MAX_GIF_FPS) : fps, seconds, decimalComma) : null;
  const cut = plan && plan.latex.length === MAX_FRAMES && plan.seconds < seconds;
  const slowed = plan && plan.fps < fps;
  return (
    <Dialog open={open} onOpenChange={(o) => { if (!busy) onOpenChange(o); }}>
      <DialogContent title="Export animation" description="Steps a slider through its motion and saves every frame at full quality, as a video or a GIF.">
        {!chosen ? <p className="text-[0.875rem] italic text-muted">Add a slider first: a definition such as a=2.</p> : <>
          <div className="mb-3 flex flex-wrap items-center gap-x-5 gap-y-2 text-[0.875rem]">
            <label className="flex items-center gap-2">Slider
              <select value={chosen.id} disabled={busy} aria-label="Slider"
                onChange={(e) => { setId(e.target.value); const r = sliders.find((s) => s.id === e.target.value); if (r) setSeconds(defaultSeconds(r)); }}
                className="rounded border border-rule bg-graph px-2 py-0.5 outline-none focus:border-text">
                {sliders.map((r) => <option key={r.id} value={r.id}>{sliderParts(r.latex, decimalComma)?.name ?? r.latex}</option>)}
              </select>
            </label>
            <Segmented value={format} onChange={setFormat} options={[{ value: "webm", label: "WebM" }, { value: "gif", label: "GIF" }]} />
            <NumberInput label="Frames per second" value={fps} onChange={setFps} min={MIN_FPS} max={MAX_FPS} disabled={busy} />
            <NumberInput label="Seconds" value={seconds} onChange={setSeconds} min={1} max={MAX_SECONDS} step={0.5} disabled={busy} />
            <NumberInput label="Width" value={width} onChange={setWidth} min={200} max={1920} disabled={busy} />
            {format === "gif" && <Check checked={loop} onChange={setLoop}>Repeat forever</Check>}
          </div>
          {format === "webm" && !webmSupported() && <p className="mb-2 text-[0.8125rem] italic text-accent">This browser cannot encode video; choose GIF.</p>}
          {plan && <p data-clip className="mb-2 text-[0.8125rem] text-muted">
            {plan.latex.length} frames: {Number(plan.seconds.toFixed(2))} s at {plan.fps} frames per second.
            {cut && ` A clip has at most ${MAX_FRAMES} frames, so it stops early.`}{slowed && ` A GIF has at most ${MAX_GIF_FPS} frames per second.`}
          </p>}
          <p className="text-[0.8125rem] italic text-muted">Plays the slider from where it is now, at its own speed and mode. Exporting takes longer than the clip.</p>
        </>}
        {progress && <p role="status" className="mt-2 text-[0.8125rem] italic text-muted">Frame {progress[0]} of {progress[1]}</p>}
        {message && <p role="alert" className="mt-2 text-[0.8125rem] italic text-accent">{message}</p>}
        <div className="mt-3 flex items-center justify-end gap-2">
          {busy ? <button onClick={() => abort.current?.abort()} className="rounded border border-rule px-3 py-1 hover:bg-hover">Cancel export</button>
            : <DialogClose className="rounded border border-rule px-3 py-1 hover:bg-hover">Close</DialogClose>}
          <button disabled={!chosen || busy || (format === "webm" && !webmSupported())} onClick={() => { void run(); }} className="rounded bg-text px-3 py-1 text-paper disabled:opacity-40">Export</button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
