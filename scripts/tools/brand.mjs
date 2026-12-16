// Generates every Locus logo asset from one definition of the mark:
//
//   node scripts/tools/brand.mjs
//
// The mark is the rose r = sin 3θ: a locus is the path a point traces under a rule. It writes
//   docs/brand/logo.svg            the mark on its tile, full bleed (and logo-dark.svg)
//   docs/brand/mark.svg            the mark alone, without its tile (and mark-dark.svg)
//   docs/banner.png                the README banner (2×), and banner-dark.png
//   public/favicon.svg             the bare mark, following the browser's light or dark scheme
//   public/favicon.ico, apple-touch-icon.png
//   src-tauri/icons/source.svg     the desktop icon (macOS margins), and every size from it
//                                  through `tauri icon`, copying only the files the repo keeps.
//
//   node scripts/tools/brand.mjs social   writes only public/social.png (the 1200×630 link-preview
//                                  card) and public/icon-192.png, icon-512.png (the web app icons).
// Needs Playwright Chromium.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync, copyFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = fileURLToPath(new URL('../../', import.meta.url));
const at = (...p) => join(root, ...p);

// The app's standard theme (src/themes/standard.css): a plot on white, as in a paper figure.
// The rose is the first curve color (matplotlib's tab10 blue); the tile is the page with its
// grid. Dark is the same page in neutral grays, with the hues lifted to read on it.
export const LIGHT = {
  ink: [[0, '#1f77b4'], [1, '#1f77b4']], tile: ['#ffffff', '#f3f3f3'],
  text: '#1f1f1f', muted: '#6b6b6b', faint: '#8a8a8a', edge: '#d6d6d6', page: '#ffffff', second: '#ff7f0e',
};
export const DARK = {
  ink: [[0, '#5ea6e8'], [1, '#5ea6e8']], tile: ['#212121', '#181818'],
  text: '#e6e6e6', muted: '#9e9e9e', faint: '#7a7a7a', edge: '#363636', page: '#181818', second: '#ffa245',
};

const hex = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));
const mix = (a, b, u) => a.map((v, k) => v + (b[k] - v) * u);

/**
 * The mark in a 1024 box.
 * tile:  draw the rounded tile (otherwise just the mark)
 * inset: margin around the tile (the macOS icon grid wants about 100)
 * small: the cut for 16–48 px, with a heavier stroke and no grid
 * round: corner radius as a fraction of the tile (0 for iOS, which rounds icons itself)
 * theme: LIGHT or DARK
 * adapt: also carry a second theme, applied under prefers-color-scheme: dark (a favicon has
 *        no other way to follow the browser). Its ink must be one solid color.
 */
export function mark({ tile = true, inset = 0, small = false, round = 0.225, theme = LIGHT, adapt = null } = {}) {
  const S = 1024, size = S - 2 * inset, rx = size * round;
  // Petals reach R/2 above the pole and R below it, so the pole sits R/4 above center.
  // Without a tile the small cut has the whole box, so it grows to fill it.
  const R = (small ? (tile ? 440 : 520) : 372) * size / S, W = (small ? (tile ? 92 : 104) : 54) * size / S;
  const C = { x: 512, y: 512 - R / 4 };
  const stops = theme.ink.map(([t, c]) => [t, hex(c)]);
  const ink = t => {
    let i = 0;
    while (i < stops.length - 2 && t > stops[i + 1][0]) i++;
    const [t0, c0] = stops[i], [t1, c1] = stops[i + 1];
    return mix(c0, c1, (t - t0) / (t1 - t0));
  };
  // One trace of the rose, from the petal tip at 30° all the way round back to it.
  const point = t => {
    const th = Math.PI / 6 + t * Math.PI, r = R * Math.sin(3 * th);
    return { x: C.x + r * Math.cos(th), y: C.y - r * Math.sin(th) };
  };
  // Short opaque segments, each colored by where it lies rather than how far along the trace it
  // is: the strands that cross, and the ends that meet, then share a color and the mark has no
  // seams.
  const N = 600;
  const along = p => p.x + p.y;
  const spread = Array.from({ length: N + 1 }, (_, i) => along(point(i / N)));
  const lo = Math.min(...spread), hi = Math.max(...spread);
  let trail = '';
  for (let i = 0; i < N; i++) {
    const p0 = point(i / N), p1 = point(Math.min(1, (i + 1.8) / N));
    const u = (along(point((i + 0.5) / N)) - lo) / (hi - lo);
    const [r, g, b] = ink(u).map(Math.round);
    trail += `<path d="M${p0.x.toFixed(2)} ${p0.y.toFixed(2)}L${p1.x.toFixed(2)} ${p1.y.toFixed(2)}" stroke="rgb(${r},${g},${b})"/>`;
  }
  const f = n => n.toFixed(1), k = size / S;
  let back = '';
  if (tile) {
    const grid = [];
    for (let j = 1; j < 8; j++) { const v = inset + size * j / 8; grid.push(`M${v} ${inset}V${inset + size}M${inset} ${v}H${inset + size}`); }
    back = `<g clip-path="url(#tile)">
    <rect x="${inset}" y="${inset}" width="${size}" height="${size}" fill="url(#bg)"/>${small ? '' : `
    <path class="rule" d="${grid.join('')}" stroke="${theme.text}" stroke-opacity=".09" stroke-width="${4 * k}"/>
    <path class="rule" d="M${inset} ${f(C.y)}H${inset + size}M${C.x} ${inset}V${inset + size}" stroke="${theme.text}" stroke-opacity=".55" stroke-width="${6 * k}"/>`}
    <rect class="edge" x="${inset}" y="${inset}" width="${size}" height="${size}" rx="${f(rx)}" fill="none" stroke="${theme.edge}" stroke-width="${(small ? 40 : 16) * k}"/>
  </g>`;
  }
  // CSS outranks presentation attributes, so the media query repaints the whole mark.
  const style = adapt ? `
  <style>@media (prefers-color-scheme: dark) {${tile ? `
    #bg stop:first-child { stop-color: ${adapt.tile[0]} } #bg stop:last-child { stop-color: ${adapt.tile[1]} }
    .rule { stroke: ${adapt.text} } .edge { stroke: ${adapt.edge} }` : ''}
    .ink path { stroke: ${adapt.ink[0][1]} }
  }</style>` : '';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${S} ${S}">
  <!-- Generated by scripts/tools/brand.mjs: the rose r = sin 3θ. -->${style}
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${theme.tile[0]}"/><stop offset="1" stop-color="${theme.tile[1]}"/></linearGradient>
    <clipPath id="tile"><rect x="${inset}" y="${inset}" width="${size}" height="${size}" rx="${f(rx)}"/></clipPath>
  </defs>
  ${back}
  <g class="ink" fill="none" stroke-width="${f(W)}" stroke-linecap="round">${trail}</g>
</svg>
`;
}

const dataUrl = (svg) => 'data:image/svg+xml;base64,' + Buffer.from(svg).toString('base64');

/** The README banner: the mark and wordmark in the app's Latin Modern, curves from the gallery behind. */
function bannerHtml(theme) {
  const { text: TEXT, edge: EDGE } = theme;
  const W = 1280, H = 400;
  const font = f => 'data:font/woff2;base64,' + readFileSync(at('src/fonts/latin-modern', f)).toString('base64');
  const path = (fn, t0, t1, n) => {
    let s = '';
    for (let i = 0; i <= n; i++) { const [x, y] = fn(t0 + (t1 - t0) * i / n); s += (i ? 'L' : 'M') + x.toFixed(1) + ' ' + y.toFixed(1); }
    return s;
  };
  const ox = 1085, oy = 200, u = 46;
  const curves = [
    // Temple Fay's butterfly, as in the gallery
    { d: path(t => { const r = Math.exp(Math.cos(t)) - 2 * Math.cos(4 * t) - Math.pow(Math.sin(t / 12), 5); return [ox + u * Math.sin(t) * r, oy - u * Math.cos(t) * r * 0.95 + 20]; }, 0, 12 * Math.PI, 6000), c: 'url(#g1)', w: 1.4, o: 0.5 },
  ];
  // the Fourier square wave
  const fourier = x => { let s = 0; for (let k = 1; k <= 9; k++) s += Math.sin((2 * k - 1) * x) / (2 * k - 1); return 4 / Math.PI * s; };
  curves.push({ d: path(t => [t, 335 - 20 * fourier((t - 700) / 60)], 640, W, 3000), c: 'url(#g2)', w: 1.6, o: 0.4 });
  // a fan of sine waves
  for (let k = 0; k < 5; k++) curves.push({ d: path(t => [t, 70 + k * 8 - (14 + k * 4) * Math.sin((t - 700) / (50 + k * 8))], 640, W, 800), c: 'url(#g2)', w: 1.1, o: 0.12 + k * 0.05 });
  const art = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}">
<defs>
  <linearGradient id="g1" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${theme.ink[0][1]}"/><stop offset="1" stop-color="${theme.ink[1][1]}"/></linearGradient>
  <linearGradient id="g2" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="${theme.second}" stop-opacity="0"/><stop offset=".35" stop-color="${theme.second}"/><stop offset="1" stop-color="${theme.second}"/></linearGradient>
  <pattern id="grid" width="40" height="40" patternUnits="userSpaceOnUse" x="10" y="5"><path d="M40 0H0V40" fill="none" stroke="${TEXT}" stroke-opacity=".10"/></pattern>
  <pattern id="minor" width="8" height="8" patternUnits="userSpaceOnUse" x="10" y="5"><path d="M8 0H0V8" fill="none" stroke="${TEXT}" stroke-opacity=".045"/></pattern>
</defs>
<rect width="${W}" height="${H}" fill="url(#minor)"/><rect width="${W}" height="${H}" fill="url(#grid)"/>
<path d="M0 ${oy + 0.5}H${W}M${ox + 0.5} 0V${H}" stroke="${TEXT}" stroke-opacity=".6"/>
${curves.map(c => `<path d="${c.d}" fill="none" stroke="${c.c}" stroke-width="${c.w}" stroke-opacity="${c.o}" stroke-linejoin="round"/>`).join('\n')}
</svg>`;
  return { W, H, html: `<!doctype html><html><head><style>
@font-face { font-family: LM; src: url(${font('lmroman10-regular.woff2')}); }
@font-face { font-family: LM; font-style: italic; src: url(${font('lmroman10-italic.woff2')}); }
html, body { margin: 0; }
.b { position: relative; width: ${W}px; height: ${H}px; overflow: hidden; border-radius: 22px; font-family: LM, serif; color: ${TEXT};
  background: ${theme.page}; box-shadow: inset 0 0 0 2px ${EDGE}; }
.art { position: absolute; inset: 0; -webkit-mask-image: linear-gradient(90deg, transparent 50%, #000 75%); mask-image: linear-gradient(90deg, transparent 50%, #000 75%); }
.lockup { position: absolute; left: 70px; top: 0; bottom: 0; display: flex; align-items: center; gap: 30px; }
.mark { width: 190px; height: 190px; margin-top: -6px; }
h1 { margin: 0; font-weight: normal; font-size: 118px; line-height: .9; letter-spacing: -1px; }
p { margin: 16px 0 0 4px; font-style: italic; font-size: 25px; color: ${theme.muted}; }
.tags { display: flex; gap: 34px; margin-top: 12px; font-size: 19px; color: ${theme.faint}; font-style: normal; letter-spacing: .3px; }
</style></head><body><div class="b">
<img class="art" src="${dataUrl(art)}">
<div class="lockup"><img class="mark" src="${dataUrl(mark({ tile: false, theme }))}"><div>
<h1>Locus</h1>
<p>A graphing calculator for the web and the desktop</p>
<p class="tags"><span>2D &amp; 3D</span><span>Calculus</span><span>Statistics</span><span>Desmos-compatible</span></p>
</div></div></div></body></html>` };
}

/** An .ico holding PNG images (supported everywhere .ico is read today). */
function ico(pngs) {
  const header = Buffer.alloc(6 + 16 * pngs.length);
  header.writeUInt16LE(0, 0); header.writeUInt16LE(1, 2); header.writeUInt16LE(pngs.length, 4);
  let offset = header.length;
  pngs.forEach(({ size, data }, i) => {
    const e = 6 + 16 * i;
    header.writeUInt8(size >= 256 ? 0 : size, e); header.writeUInt8(size >= 256 ? 0 : size, e + 1);
    header.writeUInt16LE(1, e + 4); header.writeUInt16LE(32, e + 6);
    header.writeUInt32LE(data.length, e + 8); header.writeUInt32LE(offset, e + 12);
    offset += data.length;
  });
  return Buffer.concat([header, ...pngs.map(p => p.data)]);
}

const write = (file, data) => { mkdirSync(join(file, '..'), { recursive: true }); writeFileSync(file, data); console.log(relative(root, file)); };

const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const raster = async (svg, size) => {
    await page.setViewportSize({ width: size, height: size });
    await page.setContent(`<html><body style="margin:0;background:transparent"><img src="${dataUrl(svg)}" width="${size}" height="${size}" style="display:block"></body></html>`);
    await page.locator('img').evaluate(img => img.decode());
    return page.screenshot({ omitBackground: true, clip: { x: 0, y: 0, width: size, height: size } });
  };

  if (process.argv[2] === 'social') {
    write(at('public/icon-192.png'), await raster(mark(), 192));
    write(at('public/icon-512.png'), await raster(mark(), 512));
    // The banner, scaled to the card's width, centred on the page's own grid.
    const { html } = bannerHtml(LIGHT);
    const card = await browser.newPage({ viewport: { width: 1200, height: 630 } });
    await card.setContent(html.replace('</style>', `
html, body { width: 1200px; height: 630px; background-color: #fff;
  background-image: linear-gradient(#0001 1px, transparent 1px), linear-gradient(90deg, #0001 1px, transparent 1px); background-size: 40px 40px; }
body { display: grid; place-items: center; }
.b { zoom: ${1200 / 1280}; border-radius: 0; box-shadow: none; background: #fff; }
</style>`));
    await card.evaluate(() => document.fonts.ready);
    await card.locator('.art').evaluate(img => img.decode());
    write(at('public/social.png'), await card.screenshot());
    process.exit(0);
  }

  // The favicon is the mark alone, with no tile: the tab bar is its background.
  const small = mark({ small: true, tile: false });
  write(at('docs/brand/logo.svg'), mark());
  write(at('docs/brand/logo-dark.svg'), mark({ theme: DARK }));
  write(at('docs/brand/mark.svg'), mark({ tile: false }));
  write(at('docs/brand/mark-dark.svg'), mark({ tile: false, theme: DARK }));
  // Browsers draw an SVG favicon at 16–32 px, so it is the small cut, and its ink lifts with a
  // dark browser. The .ico is the fallback for browsers without SVG favicons, so stays light.
  write(at('public/favicon.svg'), mark({ small: true, tile: false, adapt: DARK }));
  write(at('public/favicon.ico'), ico(await Promise.all([16, 32, 48].map(async size => ({ size, data: await raster(small, size) })))));
  // iOS masks the icon to its own rounded square and shows transparency as black: square tile.
  write(at('public/apple-touch-icon.png'), await raster(mark({ round: 0 }), 180));

  // Desktop icon: the tile inside the macOS icon grid, then every platform size through Tauri.
  const desktop = mark({ inset: 100 });
  write(at('src-tauri/icons/source.svg'), desktop);
  const tmp = mkdtempSync(join(tmpdir(), 'locus-icons-'));
  try {
    const png = join(tmp, 'source.png');
    writeFileSync(png, await raster(desktop, 1024));
    execFileSync(process.execPath, [at('node_modules/@tauri-apps/cli/tauri.js'), 'icon', png, '-o', join(tmp, 'out')], { cwd: root, stdio: 'ignore' });
    // Small sizes read better from the small cut.
    const smallDesktop = mark({ inset: 100, small: true });
    for (const size of [32, 64]) writeFileSync(join(tmp, 'out', `${size}x${size}.png`), await raster(smallDesktop, size));
    for (const name of readdirSync(at('src-tauri/icons'))) {
      const from = join(tmp, 'out', name);
      if (name !== 'source.svg' && existsSync(from) && statSync(from).isFile()) { copyFileSync(from, at('src-tauri/icons', name)); console.log(relative(root, at('src-tauri/icons', name))); }
    }
  } finally { rmSync(tmp, { recursive: true, force: true }); }

  for (const [theme, file] of [[LIGHT, 'docs/banner.png'], [DARK, 'docs/banner-dark.png']]) {
    const { W, H, html } = bannerHtml(theme);
    const bannerPage = await browser.newPage({ viewport: { width: W, height: H }, deviceScaleFactor: 2 });
    await bannerPage.setContent(html);
    await bannerPage.evaluate(() => document.fonts.ready);
    await bannerPage.locator('.art').evaluate(img => img.decode());
    write(at(file), await bannerPage.locator('.b').screenshot({ omitBackground: true }));
  }
} finally {
  await browser.close();
}
