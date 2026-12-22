/** A page may hold about 16 WebGL contexts. Past that the browser takes the oldest one away, and with many
 *  graphs on a page (the guide's gallery) it may never give it back. A lost context stays with its canvas,
 *  so the way out is a new canvas: `replace` is called when the graph is on screen and the browser has had
 *  its chance to restore it. Waits grow, so graphs that cannot all fit do not take contexts from each other
 *  forever; coming back into view starts afresh. */
const FIRST_WAIT = 1500, IN_VIEW_WAIT = 250, MAX_TRIES = 4;
let tries = 0;

export function replaceLost(canvas: HTMLCanvasElement, replace: () => void): () => void {
  let lost = false, visible = true, timer: ReturnType<typeof setTimeout> | undefined;
  const after = (wait: number) => {
    clearTimeout(timer);
    if (!lost || !visible || document.hidden || tries >= MAX_TRIES) return;
    timer = setTimeout(() => { tries++; replace(); }, wait);
  };
  const onLost = () => { lost = true; after(FIRST_WAIT * 2 ** tries); };
  const onRestored = () => { lost = false; clearTimeout(timer); };
  const onPage = () => { if (!document.hidden) { tries = 0; after(IN_VIEW_WAIT); } };
  const observer = new IntersectionObserver(([entry]) => {
    if (entry.isIntersecting === visible) return;
    visible = entry.isIntersecting;
    if (visible) { tries = 0; after(IN_VIEW_WAIT); }
  });
  observer.observe(canvas);
  canvas.addEventListener("webglcontextlost", onLost);
  canvas.addEventListener("webglcontextrestored", onRestored);
  document.addEventListener("visibilitychange", onPage);
  return () => {
    clearTimeout(timer);
    observer.disconnect();
    canvas.removeEventListener("webglcontextlost", onLost);
    canvas.removeEventListener("webglcontextrestored", onRestored);
    document.removeEventListener("visibilitychange", onPage);
  };
}
