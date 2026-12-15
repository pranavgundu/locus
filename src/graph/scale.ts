/** Canvases larger than this many device pixels render below full scale while interacting. */
export const LARGE_CANVAS_PIXELS = 4e6;
/** Render scale used while interacting with a large canvas. */
export const INTERACTIVE_SCALE = 0.75;

/** Device pixels per CSS pixel, capped at 2. The one place this policy lives. */
export const pixelRatio = () => Math.min(2, (typeof devicePixelRatio === "number" && devicePixelRatio) || 1);

/** Fraction of the canvas's pixels per axis to render: 1 at rest and on ordinary canvases,
 * lower only while interacting with a very large one, where fill rate limits the frame rate. */
export const renderScale = (canvasPixels: number, interacting: boolean) =>
  interacting && canvasPixels > LARGE_CANVAS_PIXELS ? INTERACTIVE_SCALE : 1;
