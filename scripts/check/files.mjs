// Files dropped on the window, saving during an animation export, and the font inside an SVG export.
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';

const url = process.env.LOCUS_URL || 'http://127.0.0.1:5197';
const dir = await mkdtemp(join(tmpdir(), 'locus-files-'));
const row = (id, latex, more) => ({ id, kind: 'expression', latex, color: 'prussian', hidden: false, lineStyle: 'solid', lineWidth: 2.5, opacity: 1, ...more });
const view = { xMin: -10, xMax: 10, yMin: -7, yMax: 7 };
await writeFile(join(dir, 'data.csv'), 'x,y\n1,2\n3,4\n');
await writeFile(join(dir, 'odd.xyz'), 'odd');
await writeFile(join(dir, 'graph.locus'), JSON.stringify({ title: 'Dropped', rows: [row('a', 'a=1', { slider: { min: 0, max: 10, step: 0.01 } }), row('b', 'y=ax'), { id: 'bad', kind: 'note' }], view }));
await writeFile(join(dir, 'picture.png'), await readFile(new URL('../../public/icon-192.png', import.meta.url)));

const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, acceptDownloads: true });
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  await page.goto(url);
  await page.waitForSelector('[data-math-editor]');
  const saved = () => page.evaluate(() => JSON.parse(sessionStorage.getItem('locus:autosave:v1')));
  const until = async (what, test) => {
    for (let i = 0; i < 100; i++) { const graph = await saved(); if (graph && test(graph)) return graph; await page.waitForTimeout(100); }
    throw new Error(`Timed out: ${what}`);
  };
  const count = (graph, kind) => graph.rows.filter(r => r.kind === kind).length;
  const cdp = await context.newCDPSession(page);
  const drop = async (names, x, y) => {
    const data = { items: [], files: names.map(name => join(dir, name)), dragOperationsMask: 1 };
    for (const type of ['dragEnter', 'dragOver', 'drop']) await cdp.send('Input.dispatchDragEvent', { type, x, y, data });
  };

  await drop(['data.csv'], 800, 400);
  await until('a table from a file dropped on the graph', g => count(g, 'table') === 1);
  await drop(['picture.png', 'data.csv'], 700, 20);
  await until('a picture and a table dropped on the toolbar', g => count(g, 'image') === 1 && count(g, 'table') === 2);
  await drop(['odd.xyz'], 100, 400);
  await page.getByText('Locus cannot open odd.xyz').waitFor();
  await drop(['graph.locus'], 800, 400);
  await page.getByText('1 damaged row was left out. The graph you had is in Version history').waitFor();
  const opened = await until('a dropped graph', g => g.title === 'Dropped');
  assert.equal(opened.rows.length, 2);
  assert.equal(context.pages().length, 1);
  console.log('PASS files dropped anywhere open or are added');

  await page.getByRole('button', { name: 'Export', exact: true }).click();
  const download = page.waitForEvent('download');
  await page.getByRole('menuitem', { name: 'Export SVG' }).click();
  assert.match(await readFile(await (await download).path(), 'utf8'), /@font-face\{font-family:"Latin Modern"[^}]*url\(data:font\/woff2;base64,/);
  console.log('PASS an SVG carries the font its numbers are set in');

  await page.getByRole('button', { name: 'Export', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Export animation…' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Export', exact: true }).click();
  await page.waitForFunction(() => Number(/Frame (\d+)/.exec(document.querySelector('[role=dialog]')?.textContent ?? '')?.[1]) > 10);
  await page.waitForTimeout(2500);
  assert.equal((await saved()).rows[0].latex, 'a=1');
  await page.reload();
  await page.waitForSelector('[data-math-editor]');
  assert.equal((await saved()).rows[0].latex, 'a=1');
  console.log('PASS a reload during an animation export keeps the slider where it was');
} finally {
  await browser.close();
  await rm(dir, { recursive: true });
}
