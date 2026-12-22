// Embedding: Export > Embed on a website… makes an <iframe> snippet; put on another page, the iframe shows
// just the graph (drawn, not blank), can show the expression list.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5199';
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ['node_modules/vite/bin/vite.js', '--port', '5199', '--strictPort', '--host', '127.0.0.1'], { stdio: 'ignore' });
const browser = await chromium.launch({ headless: true });
const errors = [], failures = [];
let checks = 0;

const check = async (name, run) => {
  try { await run(); checks++; console.log(`PASS ${name}`); }
  catch (error) { failures.push({ name, error: String(error) }); console.error(`FAIL ${name}: ${error}`); }
};
/** How many dark pixels a screenshot of `locator` has: a drawn graph has thousands, a blank one none. */
const inkOf = async (page, locator) => {
  const png = (await locator.screenshot()).toString('base64');
  return page.evaluate(async png => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob());
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height), context = canvas.getContext('2d');
    context.drawImage(bitmap, 0, 0);
    const data = context.getImageData(0, 0, bitmap.width, bitmap.height).data;
    let ink = 0;
    for (let i = 0; i < data.length; i += 4) if (data[i] + data[i + 1] + data[i + 2] < 300) ink++;
    return ink;
  }, png);
};
const hostWith = async (context, html) => {
  const page = await context.newPage();
  page.on('pageerror', error => errors.push(String(error)));
  // Production snippets always use the public origin. Exercise this build
  // in the host after checking the unmodified snippet in the dialog test.
  html = html.replaceAll("https://locus.gundu.dev/", new URL("/", url).href);
  await page.setContent(`<body style="margin:12px;font:16px sans-serif">${html}</body>`);
  return page;
};
const frameOf = async (page, match) => {
  for (let i = 0; i < 100; i++) {
    const frame = page.frames().find(f => f.url().startsWith(url) && match(f.url()));
    if (frame) { await frame.waitForSelector('[data-plot]', { timeout: 30_000 }); return frame; }
    await page.waitForTimeout(200);
  }
  throw new Error('the embedded frame did not load');
};
const stateIn = frame => frame.evaluate(async () => {
  const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
  const { useGraph } = await import(loaded('/src/state/store.ts'));
  const s = useGraph.getState();
  return { title: s.title, latex: s.rows.filter(r => r.kind === 'expression').map(r => r.latex) };
});
const snippet = html => /<iframe[^>]*>/.exec(html)?.[0];
const attribute = (tag, name) => new RegExp(`${name}="([^"]*)"`).exec(tag)?.[1].replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&');

try {
  for (let attempt = 0; ; attempt++) {
    try { const response = await fetch(url, { signal: AbortSignal.timeout(1000) }); if (response.ok) break; } catch {}
    if (attempt >= 60) throw new Error('Vite did not become ready');
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  const context = await browser.newContext({ viewport: { width: 1100, height: 800 }, permissions: ['clipboard-read', 'clipboard-write'] });
  const app = await context.newPage();
  app.on('pageerror', error => errors.push(String(error)));
  await app.goto(url, { timeout: 60_000 });
  await app.waitForSelector('[data-math-editor]');
  await app.evaluate(async () => {
    const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
    const [{ useGraph }, model] = await Promise.all([import(loaded('/src/state/store.ts')), import(loaded('/src/state/model.ts'))]);
    useGraph.setState({ title: 'Embedded <demo> & "co"', rows: [model.expression('y=a x^{2}', 'prussian', { id: 'one' }), model.expression('a=1', 'ink', { id: 'two' })], selection: [], focus: null, active: null, past: [], future: [] });
  });
  let code = '';

  await check('the dialog makes an iframe snippet that follows its options', async () => {
    await app.getByRole('button', { name: 'Export' }).click();
    await app.getByRole('menuitem', { name: 'Embed on a website…' }).click();
    const box = app.getByLabel('Embed code');
    await box.waitFor();
    code = await box.inputValue();
    const tag = snippet(code);
    assert.ok(tag, code);
    assert.equal(new URL(attribute(tag, 'src')).origin, 'https://locus.gundu.dev');
    assert.match(attribute(tag, 'src'), /\?embed=1#g=1\.[A-Za-z0-9_-]+$/);
    assert.equal(attribute(tag, 'title'), 'Embedded <demo> & "co"', 'the title is escaped in the attribute and reads back the same');
    assert.ok(!/title="[^"]*[<>]/.test(tag), 'no raw angle brackets in an attribute');
    await app.getByLabel('Show the expression list').check();
    await app.getByLabel('Width', { exact: true }).fill('500');
    const changed = snippet(await box.inputValue());
    assert.match(attribute(changed, 'src'), /\?embed=list#g=/);
    assert.equal(attribute(changed, 'width'), '500');
    await app.getByLabel('Show the expression list').uncheck();
    await app.getByLabel('Width', { exact: true }).fill('640');
    await app.getByRole('button', { name: 'Copy code' }).click();
    await app.getByText('Embed code copied').waitFor();
    assert.equal(await app.evaluate(() => navigator.clipboard.readText()), await box.inputValue());
  });

  await check('on another page the iframe shows the graph and nothing of the app around it', async () => {
    const host = await hostWith(context, `<p>An article about parabolas.</p>${code.replace(/<iframe[^>]*>/, tag => tag)}`);
    const frame = await frameOf(host, u => u.includes('embed=1'));
    assert.deepEqual((await stateIn(frame)).latex, ['y=a x^{2}', 'a=1']);
    assert.equal(await frame.locator('.graph-toolbar').count(), 0, 'no toolbar');
    assert.equal(await frame.locator('[aria-label="Expressions"]').count(), 0, 'no expression list');
    assert.ok(await frame.getByRole('link', { name: /Open in Locus/ }).isVisible());
    await host.waitForTimeout(2500);
    const ink = await inkOf(host, host.locator('iframe'));
    assert.ok(ink > 800, `the graph is drawn, not blank (${ink} dark pixels)`);
    assert.equal(await frame.evaluate(() => sessionStorage.getItem('locus:autosave:v1')), null, 'nothing is saved in the visitor\'s browser');
    await host.close();
  });

  await check('?embed=list shows the expression list where there is room, and not in a narrow frame', async () => {
    const link = attribute(snippet(code), 'src').replace('embed=1', 'embed=list');
    const host = await hostWith(context, `<iframe src="${link}" width="700" height="420" style="border:0"></iframe><iframe src="${link}" width="400" height="420" style="border:0"></iframe>`);
    for (const [index, listed] of [[0, true], [1, false]]) {
      const frame = await (async () => {
        for (let i = 0; i < 100; i++) {
          const f = host.frames().filter(f => f.url().startsWith(url))[index];
          if (f) { await f.waitForSelector('[data-plot]', { timeout: 30_000 }); return f; }
          await host.waitForTimeout(200);
        }
        throw new Error('frame did not load');
      })();
      assert.equal(await frame.locator('[aria-label="Expressions"]').count() > 0, listed, listed ? 'the list is shown at 700px' : 'the list is left out at 400px');
    }
    await host.close();
  });

  await check('?embed=list plays sliders and the ticker', async () => {
    const link = attribute(snippet(code), 'src').replace('embed=1', 'embed=list');
    const host = await hostWith(context, `<iframe src="${link}" width="700" height="420"></iframe>`);
    const frame = await frameOf(host, u => u.includes('embed=list'));
    const value = () => frame.getByRole('slider', { name: 'Slider a' }).getAttribute('aria-valuenow');
    await frame.getByRole('button', { name: 'Play', exact: true }).click();
    await frame.waitForFunction(() => document.querySelector('[role="slider"]')?.getAttribute('aria-valuenow') !== '1', null, { timeout: 10_000 });
    await frame.getByRole('button', { name: 'Pause', exact: true }).click();
    const paused = await value();
    await frame.evaluate(async () => {
      const loaded = name => performance.getEntriesByType('resource').map(e => e.name).find(u => new URL(u).pathname === name) || name;
      const { useGraph } = await import(loaded('/src/state/store.ts'));
      useGraph.getState().setSettings({ ticker: 'a\\to a+1' });
    });
    await frame.getByRole('button', { name: 'Play ticker' }).click();
    await frame.waitForFunction(before => document.querySelector('[role="slider"]')?.getAttribute('aria-valuenow') !== before, paused, { timeout: 10_000 });
    await host.close();
  });

  await check('a touch device types into an embed with the system keyboard', async () => {
    const touch = await browser.newContext({ viewport: { width: 640, height: 420 }, hasTouch: true, isMobile: true });
    const page = await touch.newPage();
    page.on('pageerror', error => errors.push(String(error)));
    const link = new URL(attribute(snippet(code), 'src').replace('embed=1', 'embed=list'));
    await page.goto(new URL(link.search + link.hash, url).href);
    await page.locator('[data-math-editor] .math-field').first().tap();
    await page.waitForFunction(() => document.activeElement?.tagName === 'TEXTAREA');
    assert.notEqual(await page.evaluate(() => document.activeElement.getAttribute('inputmode')), 'none');
    await touch.close();
  });

  await check('theme=dark fixes the colours', async () => {
    const link = attribute(snippet(code), 'src') + '';
    const host = await hostWith(context, `<iframe src="${link.replace('embed=1', 'embed=1&theme=dark')}" width="500" height="320"></iframe>`);
    const frame = await frameOf(host, u => u.includes('theme=dark'));
    assert.equal(await frame.evaluate(() => document.documentElement.dataset.theme), 'dark');
    await host.close();
  });

  await check('a broken link says so', async () => {
    const host = await hostWith(context, `<iframe src="${url}/?embed=1#g=1.AAAA" width="500" height="320"></iframe>`);
    const frame = await frameOf(host, u => u.includes('embed=1'));
    await frame.getByRole('alert').filter({ hasText: /damaged|not a Locus graph/ }).waitFor();
    await host.close();
  });

  await check('"Open in Locus" opens the graph in the app', async () => {
    const host = await hostWith(context, code);
    const frame = await frameOf(host, u => u.includes('embed=1'));
    const popup = context.waitForEvent('page');
    await frame.getByRole('link', { name: /Open in Locus/ }).click();
    const page = await popup;
    page.on('pageerror', error => errors.push(String(error)));
    assert.ok(!page.url().includes('embed'), page.url());
    await page.waitForSelector('[data-math-editor]');
    await page.waitForFunction(() => document.querySelector('input[aria-label="Graph title"]')?.value === 'Embedded <demo> & "co"', null, { timeout: 30_000 });
    await page.close();
    await host.close();
  });

  await check('no page errors', async () => assert.deepEqual(errors, []));
} finally {
  await browser.close();
  server?.kill();
}
if (failures.length) {
  console.error(`\n${failures.length} embed check(s) failed`);
  process.exit(1);
}
console.log(`\nAll ${checks} embed checks passed.`);
