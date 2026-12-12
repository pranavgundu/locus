// Real CDP input at the rates real devices produce. Continuous gestures are sent
// on a fixed clock without waiting for the page, as hardware does while a page is busy.
export const sleep = ms => new Promise(r => setTimeout(r, ms));

export async function paced(count, intervalMs, send) {
  const start = performance.now(), sent = [];
  for (let i = 0; i < count; i++) {
    const wait = start + i * intervalMs - performance.now();
    if (wait > 0) await sleep(wait);
    sent.push(send(i));
  }
  await Promise.all(sent);
}

const plot = async page => {
  const box = await page.locator('[data-plot]').boundingBox();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2, box };
};
const wheelAt = async (page, steps, hz, deltaY, modifier) => {
  const c = await plot(page);
  await page.mouse.move(c.x, c.y);
  if (modifier) await page.keyboard.down(modifier);
  try { await paced(steps, 1000 / hz, () => page.mouse.wheel(0, deltaY)); }
  finally { if (modifier) await page.keyboard.up(modifier); }
};
const drag = async (page, dx, dy, steps = 48, hz = 60, buttons = true, dwell = 0) => {
  const c = await plot(page);
  const x0 = c.x - dx / 2, y0 = c.y - dy / 2;
  await page.mouse.move(x0, y0);
  if (buttons) await page.mouse.down();
  await paced(steps, 1000 / hz, i => page.mouse.move(x0 + dx * (i + 1) / steps, y0 + dy * (i + 1) / steps));
  if (dwell) await sleep(dwell);
  if (buttons) await page.mouse.up();
};
const lastEditor = (page, scenario) => page.locator('[data-math-editor]').nth(scenario.rows.length - 1);
const undoKey = process.platform === 'darwin' ? 'Meta+z' : 'Control+z';

// kind: continuous gestures are judged on frame pacing and input latency;
// discrete ones on key-to-paint and edit-to-graph.
export const GESTURES = {
  'zoom-in': { modes: ['2d', '3d'], kind: 'continuous', about: 'trackpad scroll zoom, 60 Hz, 8x in 0.8 s',
    run: page => wheelAt(page, 48, 60, -24) },
  'zoom-out': { modes: ['2d', '3d'], kind: 'continuous', about: 'trackpad scroll zoom out, 8x in 0.8 s',
    run: page => wheelAt(page, 48, 60, 24) },
  pinch: { modes: ['2d', '3d'], kind: 'continuous', about: 'trackpad pinch (ctrl+wheel), 120 Hz',
    run: page => wheelAt(page, 96, 120, -2, 'Control') },
  'wheel-notch': { modes: ['2d', '3d'], kind: 'continuous', about: 'mouse wheel, 10 notches at 12 Hz',
    run: page => wheelAt(page, 10, 12, -100) },
  'long-zoom': { modes: ['2d', '3d'], kind: 'continuous', about: '3 s sustained zoom in then out; does lag accumulate?',
    run: async page => { await wheelAt(page, 90, 60, -12); await wheelAt(page, 90, 60, 12); } },
  pan: { modes: ['2d'], kind: 'continuous', about: 'drag 420x160 px over 0.8 s',
    run: page => drag(page, 420, 160) },
  fling: { modes: ['2d'], kind: 'continuous', about: 'fast drag 700 px in 0.15 s',
    run: page => drag(page, 700, 0, 9) },
  orbit: { modes: ['3d'], kind: 'continuous', about: 'drag-rotate 320x80 px over 0.8 s, pause, release (a release while still moving leaves a deliberate inertial spin)',
    run: page => drag(page, 320, 80, 48, 60, true, 150) },
  hover: { modes: ['2d'], kind: 'continuous', about: 'move across the plot without pressing (tracing, hit tests)',
    run: page => drag(page, 600, 40, 60, 60, false) },
  resize: { modes: ['2d', '3d'], kind: 'continuous', about: 'shrink the window in 12 steps',
    run: async (page, scenario, ctx) => {
      for (let i = 1; i <= 12; i++) {
        await page.setViewportSize({ width: Math.round(ctx.width * (1 - 0.2 * i / 12)), height: Math.round(ctx.height * (1 - 0.15 * i / 12)) });
        await sleep(30);
      }
    } },
  'scroll-list': { modes: ['2d', '3d'], kind: 'continuous', minRows: 10, about: 'scroll the expression list',
    run: async page => {
      const list = await page.locator('[data-math-editor]').first().boundingBox();
      await page.mouse.move(list.x + list.width / 2, list.y + 200);
      await paced(40, 1000 / 60, () => page.mouse.wheel(0, 30));
      await paced(40, 1000 / 60, () => page.mouse.wheel(0, -30));
    } },
  slider: { modes: ['2d', '3d'], kind: 'continuous', needsSlider: true, about: 'drag a slider across its track over 1 s',
    run: async page => {
      const thumb = page.locator('[role="slider"]').first();
      const box = await thumb.boundingBox(), track = await thumb.locator('xpath=ancestor::span[@data-orientation][1]').boundingBox();
      const x0 = box.x + box.width / 2, y = box.y + box.height / 2, x1 = track.x + track.width - 2;
      await page.mouse.move(x0, y);
      await page.mouse.down();
      await paced(60, 1000 / 60, i => page.mouse.move(x0 + (x1 - x0) * (i + 1) / 60, y));
      await page.mouse.up();
    } },
  play: { modes: ['2d', '3d'], kind: 'animation', needsSlider: true, about: 'slider playback for 2 s',
    run: async page => {
      await page.getByRole('button', { name: 'Play', exact: true }).first().click();
      await sleep(2000);
      await page.getByRole('button', { name: 'Pause', exact: true }).first().click();
    } },
  // Typing at ~100 ms per key, through the invalid intermediate state "…+".
  type: { modes: ['2d', '3d'], kind: 'discrete', about: 'append "+0.5" to the last expression',
    run: async (page, scenario) => {
      await lastEditor(page, scenario).click();
      await page.keyboard.press('End');
      await sleep(150);
      for (const key of ['+', '0', '.', '5']) { await page.keyboard.press(key); await sleep(100); }
    } },
  'type-new': { modes: ['2d', '3d'], kind: 'discrete', needsTyped: true, about: 'type the expression into a new row from scratch',
    run: async (page, scenario) => {
      await lastEditor(page, scenario).click();
      await page.keyboard.press('End');
      await page.keyboard.press('Enter');
      await sleep(200);
      for (const key of scenario.typed) { await page.keyboard.press(key); await sleep(90); }
    } },
  undo: { modes: ['2d', '3d'], kind: 'discrete', about: 'undo an edit',
    setup: async (page, scenario) => {
      await page.evaluate(id => {
        const { useGraph } = window.__locus;
        const row = useGraph.getState().rows.find(r => r.id === id);
        useGraph.getState().updateRow(id, { latex: `${row.latex}+0.5` });
      }, scenario.rows.at(-1).id);
    },
    run: async page => { await page.keyboard.press(undoKey); } },
};
