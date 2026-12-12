// What the screen actually showed, independent of how the app works inside.
// Composited frames come from CDP screencast, which sends a frame only when the
// picture changes (up to the display rate). They are reduced to luminance grids over the plot and compared with
// the final frame.
import { decodeFrames } from './page.js';

export async function startScreencast(cdp, viewportWidth) {
  const frames = [];
  const onFrame = f => {
    frames.push({ data: f.data, type: 'image/jpeg', t: f.metadata.timestamp * 1000 });
    cdp.send('Page.screencastFrameAck', { sessionId: f.sessionId }).catch(() => {});
  };
  cdp.on('Page.screencastFrame', onFrame);
  await cdp.send('Page.startScreencast', { format: 'jpeg', quality: 70, maxWidth: Math.min(960, viewportWidth), everyNthFrame: 1 });
  return async () => {
    const end = Date.now();
    await cdp.send('Page.stopScreencast').catch(() => {});
    cdp.off('Page.screencastFrame', onFrame);
    return { frames, end };
  };
}

// Fraction of grid cells whose luminance differs by more than `tolerance` (JPEG noise).
const distance = (a, b, tolerance = 28) => {
  let n = 0;
  for (let i = 0; i < a.length; i++) if (Math.abs(a[i] - b[i]) > tolerance) n++;
  return n / a.length;
};

export async function decode(analyzer, frames, crop, gridWidth = 160) {
  const out = [];
  for (let i = 0; i < frames.length; i += 40)
    out.push(...await analyzer.evaluate(decodeFrames, { frames: frames.slice(i, i + 40).map(({ data, type }) => ({ data, type })), crop, gridWidth }));
  return out;
}

/** frames: [{t (page ms), lum}], sorted; end: when capture stopped (page ms). */
export function visualMetrics(frames, firstInput, lastInput, end) {
  if (frames.length < 2) return { captureFps: null, visualResponse: null, visualSettle: null, visualProgress: 0, stillChanging: false, flicker: 0, worstJumpPct: 0 };
  const final = frames.at(-1).lum;
  const before = [...frames].reverse().find(f => f.t <= firstInput) ?? frames[0];
  const changed = 0.002;
  const response = frames.find(f => f.t > firstInput && distance(f.lum, before.lum) > changed);
  // First frame after the last input from which the screen stays at its final image.
  let settled = null;
  for (let i = frames.length - 1; i >= 0 && frames[i].t >= lastInput && distance(frames[i].lum, final) <= changed; i--) settled = frames[i];
  // Frames arrive only on change, so a change shortly before capture stopped means
  // the screen never came to rest (animation, refinement loop).
  const lastChange = [...frames].reverse().find((f, i, r) => i + 1 < r.length && distance(f.lum, r[i + 1].lum) > changed);
  const stillChanging = !!lastChange && lastChange.t > end - 400 && lastChange.t > lastInput + 400;
  // After input stops the picture should converge on its final state. Count frames
  // where it jumps back away from it (flicker, a graph vanishing and reappearing).
  const after = frames.filter(f => f.t >= lastInput);
  let closest = Infinity, flicker = 0, worstJump = 0;
  for (const f of after) {
    const d = distance(f.lum, final);
    if (d > closest + 0.05) { flicker++; worstJump = Math.max(worstJump, d - closest); }
    closest = Math.min(closest, d);
  }
  // Speed-index style: area above the visual-completeness curve after the input stops.
  const start = after[0] ? distance(after[0].lum, final) : 0;
  let progress = 0;
  for (let i = 0; i + 1 < after.length; i++)
    progress += (start > changed ? distance(after[i].lum, final) / start : 0) * (after[i + 1].t - after[i].t);
  // One-frame flashes at any time, including mid-gesture: a frame that differs
  // sharply from both neighbours while the neighbours agree with each other.
  let transients = 0;
  for (let i = 1; i + 1 < frames.length; i++) {
    if (frames[i].t < firstInput) continue;
    const prev = frames[i - 1].lum, next = frames[i + 1].lum, here = frames[i].lum;
    const jump = Math.min(distance(here, prev), distance(here, next));
    if (jump > 0.05 && distance(prev, next) < jump / 3) transients++;
  }
  const span = (end - frames[0].t) / 1000;
  return {
    captureFps: +(frames.length / Math.max(0.001, span)).toFixed(1),
    visualResponse: response ? +(response.t - firstInput).toFixed(1) : null,
    visualSettle: settled ? +Math.max(0, settled.t - lastInput).toFixed(1) : frames.at(-1).t < lastInput ? 0 : null,
    visualProgress: +progress.toFixed(1),
    stillChanging,
    flicker: flicker + transients,
    transients,
    worstJumpPct: +(100 * worstJump).toFixed(1),
  };
}

/**
 * App state can be final while the screen is not (a shader still compiling, a
 * fallback still drawn). Screenshot the plot until two in a row match.
 * Returns the PNG (base64) and when the pixels stopped changing (page ms).
 */
export async function waitStable(page, analyzer, clip, { interval = 200, timeout = 10000 } = {}) {
  const deadline = Date.now() + timeout;
  let previous = null, since = null;
  for (;;) {
    const at = await page.evaluate(() => performance.now());
    const shot = (await page.screenshot({ clip })).toString('base64');
    if (previous && await screenshotMismatch(analyzer, previous, shot, { x: 0, y: 0, w: 1, h: 1 }) < 0.05) return { shot, stableAt: since, stable: true };
    if (Date.now() > deadline) return { shot, stableAt: null, stable: false };
    previous = shot; since = at;
    await new Promise(r => setTimeout(r, interval));
  }
}

/** % of the plot that differs between two exact screenshots (PNG). */
export async function screenshotMismatch(analyzer, a, b, crop) {
  const [x, y] = await analyzer.evaluate(decodeFrames, { frames: [a, b].map(data => ({ data, type: 'image/png' })), crop, gridWidth: 360 });
  return +(100 * distance(x, y, 40)).toFixed(2);
}

/** Lossless PNG of the page (or a CSS-pixel clip) straight from the compositor, as base64. */
export async function losslessShot(cdp, clip) {
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png', fromSurface: true, captureBeyondViewport: false,
    ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
  return data;
}

// Runs in the analyzer page: decodes both PNGs at full size and counts pixels with any channel difference.
export async function exactPixelDiff({ a, b }) {
  const read = async data => {
    const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob());
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height), ctx = canvas.getContext('2d', { willReadFrequently: true });
    ctx.drawImage(bitmap, 0, 0);
    const out = { w: bitmap.width, h: bitmap.height, px: ctx.getImageData(0, 0, bitmap.width, bitmap.height).data };
    bitmap.close();
    return out;
  };
  const [x, y] = [await read(a), await read(b)];
  if (x.w !== y.w || x.h !== y.h) return { diff: Infinity, total: x.w * x.h, sizeMismatch: true };
  let diff = 0;
  for (let i = 0; i < x.px.length; i += 4)
    if (x.px[i] !== y.px[i] || x.px[i + 1] !== y.px[i + 1] || x.px[i + 2] !== y.px[i + 2] || x.px[i + 3] !== y.px[i + 3]) diff++;
  return { diff, total: x.w * x.h, sizeMismatch: false };
}

/**
 * Lossless comparison of two PNG shots (base64): zero differing pixels is the pass criterion.
 * Use it for "cold load at view V" against "pan away and back, wait for settle" (shots taken with
 * losslessShot after waitStable). This is in addition to the luminance-grid comparison above.
 */
export async function losslessMismatch(analyzer, a, b) {
  const { diff, total, sizeMismatch } = await analyzer.evaluate(exactPixelDiff, { a, b });
  return { diffPixels: diff, totalPixels: total, sizeMismatch, identical: !sizeMismatch && diff === 0 };
}
