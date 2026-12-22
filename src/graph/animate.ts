import { useGraph } from "../state/store";
import { sceneIdle, setExactFrames } from "../engine/scene";
import { planFrames } from "../state/frames";
import type { Row } from "../state/model";
import { holdRows } from "../io/current";
import { captureSequence, exportBlob } from "./exporter";
import { GifEncoder, MAX_GIF_FPS } from "./gif";
import { WebmEncoder } from "./webm";

export type AnimationOptions = {
  id: string; fps: number; seconds: number;
  /** Width of the file in pixels; the height follows the graph's shape. */
  width: number;
  format: "webm" | "gif";
  /** GIF only: repeat forever (a WebM is looped by the player). */
  loop: boolean;
  onProgress?: (done: number, total: number) => void;
  signal?: AbortSignal;
};

const frames = (n: number) => new Promise<void>(resolve => { const step = (left: number) => left <= 0 ? resolve() : requestAnimationFrame(() => step(left - 1)); step(n); });

/** Wait until the scene engine has taken in the change and finished sampling it (bounded). */
export async function sceneSettled(timeoutMs = 20000) {
  const end = performance.now() + timeoutMs;
  // The engine starts on the next frame; give it two before judging it idle.
  await frames(2);
  while (!sceneIdle() && performance.now() < end) await frames(1);
}

/** Export a playing slider as an animation. Returns a message to show, or null. The graph is restored
 *  afterwards, and saved as it was meanwhile; if something else opens or undoes the graph, the export stops and leaves it be. */
export async function exportAnimation(o: AnimationOptions): Promise<string | null> {
  const { rows: original, settings } = useGraph.getState();
  const plan = planFrames(original, o.id, o.format === "gif" ? Math.min(o.fps, MAX_GIF_FPS) : o.fps, o.seconds, settings.decimalComma);
  if (!plan) return "That row is not a slider.";
  let message: string | null = null;
  const paused = original.map((r): Row => r.kind === "expression" && r.playing ? { ...r, playing: false } : r);
  // Playback and the scene engine are paused-state aware: stop live playback, then drive the slider ourselves.
  let replaced = false;
  const { past } = useGraph.getState();
  const unsubscribe = useGraph.subscribe(s => { if (s.past !== past && !replaced) { replaced = true; holdRows(null); } });
  holdRows(original);
  useGraph.setState({ rows: paused });
  setExactFrames(true);
  let blob: Blob | null = null;
  try {
    await sceneSettled();
    await captureSequence({ width: o.width }, async (capture, info) => {
      const gif = o.format === "gif" ? new GifEncoder(info.width, info.height, plan.fps, o.loop) : null;
      const webm = o.format === "webm" ? await WebmEncoder.create(info.width, info.height, plan.fps) : null;
      if (o.format === "webm" && !webm) { message = "This browser cannot encode WebM video. Use GIF."; return; }
      try {
        for (let i = 0; i < plan.latex.length; i++) {
          if (o.signal?.aborted) { message = "Export cancelled."; return; }
          if (replaced) { message = "The graph changed during the export."; return; }
          useGraph.setState(s => ({ rows: s.rows.map(r => r.id === o.id && r.kind === "expression" ? { ...r, latex: plan.latex[i] } : r) }));
          await sceneSettled();
          const canvas = await capture();
          if (!canvas || replaced) { message = "The graph changed during the export."; return; }
          if (gif) gif.addFrame(canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height).data);
          else await webm!.addFrame(canvas);
          o.onProgress?.(i + 1, plan.latex.length);
        }
        blob = new Blob([(gif ? gif.finish() : await webm!.finish()) as BlobPart], { type: gif ? "image/gif" : "video/webm" });
        if (info.clamped) message = `The size was reduced to ${info.width} x ${info.height} pixels, the most one export can hold.`;
      } finally { webm?.close(); }
    });
  } finally {
    setExactFrames(false);
    unsubscribe();
    if (!replaced) useGraph.setState({ rows: original });
    holdRows(null);
  }
  if (blob) exportBlob(blob, o.format);
  return message;
}

