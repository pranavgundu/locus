/**
 * Typesets every expression in the corpus twice, with the mathfield and with KaTeX (a LaTeX
 * implementation, used here only as a reference), and measures both so a script can flag
 * differences. `?cat=signs&from=0&to=40` picks rows; `window.__rows` holds the measurements.
 */
import katex from "katex";
import "katex/dist/katex.min.css";
import { ready, renderStatic } from "../../src/mathfield";
import "../../src/mathfield/editor.css";
import { CORPUS as BASE } from "./mathfield-corpus";
import { CORPUS2 } from "./mathfield-corpus2";
const CORPUS: Record<string, string[]> = { ...BASE, ...CORPUS2 };

const SIZE = Number(new URLSearchParams(location.search).get("size") ?? 36);
declare global { interface Window { __rows: Row[] } }
type Row = { cat: string; latex: string; ours: Box; ref: Box };
type Box = { w: number; top: number; bottom: number };

/** Ink extents of everything in `root` relative to the baseline marker, from text and rules. */
function measure(root: HTMLElement, marker: HTMLElement): Box {
  const base = marker.getBoundingClientRect().bottom;
  let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity;
  const add = (r: DOMRect) => {
    if (r.width === 0 && r.height === 0) return;
    left = Math.min(left, r.left); right = Math.max(right, r.right);
    top = Math.min(top, r.top); bottom = Math.max(bottom, r.bottom);
  };
  for (const hidden of Array.from(root.querySelectorAll(".katex-mathml"))) hidden.setAttribute("data-skip", "1");
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, { acceptNode: (n) => (n.parentElement?.closest("[data-skip]") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT) });
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (!n.textContent?.trim() && !(n.textContent ?? "").length) continue;
    const range = document.createRange();
    range.selectNodeContents(n);
    // Glyph ink is about the em box minus the leading; trim to the cap/descender band.
    for (const r of Array.from(range.getClientRects())) {
      const h = r.height;
      add(new DOMRect(r.left, r.top + h * 0.17, r.width, h * 0.62));
    }
  }
  // Drawn parts, as thin rects at their ink: our fraction rule is a pseudo-element on the box's
  // middle, our bar and radical sit at the radicand's top and bottom; KaTeX's are elements.
  for (const el of Array.from(root.querySelectorAll<HTMLElement>(".mf-frac"))) { const r = el.getBoundingClientRect(); add(new DOMRect(r.left, r.top + r.height / 2, r.width, 1)); }
  for (const el of Array.from(root.querySelectorAll<HTMLElement>(".mf-radicand"))) { const r = el.getBoundingClientRect(); add(new DOMRect(r.left, r.top, r.width, 1)); add(new DOMRect(r.left, r.bottom - 0.08 * SIZE, r.width, 1)); }
  for (const el of Array.from(root.querySelectorAll<HTMLElement>(".mf-tall > .mf-fence"))) { const r = el.getBoundingClientRect(); add(new DOMRect(r.left, r.top, r.width, r.height)); }
  for (const el of Array.from(root.querySelectorAll<HTMLElement>(".frac-line, .sqrt-line, svg, .stretchy"))) add(el.getBoundingClientRect());
  return { w: right - left, top: (base - top) / SIZE, bottom: (bottom - base) / SIZE };
}

ready.then(async () => {
  await document.fonts.ready;
  const params = new URLSearchParams(location.search);
  const cats = params.get("cat") ? [params.get("cat")!] : Object.keys(CORPUS);
  const root = document.getElementById("root")!;
  const style = document.createElement("style");
  style.textContent = `.cmp{display:grid;grid-template-columns:230px 1fr 1fr;gap:0 16px;align-items:baseline;border-bottom:1px dotted #ccc;padding:4px 0}
  .cmp small{font:10px monospace;color:#888;word-break:break-all}.cell{font-size:${SIZE}px;line-height:1.25;white-space:nowrap;min-height:50px}
  .cell .katex-display{display:inline-block;margin:0}.cell .katex{font-size:1em}.bl{display:inline-block;width:0;height:0}.line{display:inline-block}`;
  document.head.append(style);
  const rows: Row[] = [];
  for (const cat of cats) {
    const list = CORPUS[cat];
    const from = Number(params.get("from") ?? 0), to = Number(params.get("to") ?? list.length);
    for (const latex of list.slice(from, to)) {
      const row = document.createElement("div");
      row.className = "cmp";
      const label = document.createElement("small");
      label.textContent = `${cat}: ${latex}`;
      const ours = document.createElement("div");
      ours.className = "cell math-field mf-field";
      ours.style.font = `${SIZE}px/1.25 "Latin Modern"`;
      ours.innerHTML = `<span class="line"><span class="bl"></span><span class="mf-content">${renderStatic(latex)}</span></span>`;
      const ref = document.createElement("div");
      ref.className = "cell";
      const line = document.createElement("span");
      line.className = "line";
      line.innerHTML = `<span class="bl"></span>`;
      const holder = document.createElement("span");
      line.append(holder);
      try { katex.render(latex, holder, { displayMode: true, throwOnError: false }); } catch (e) { holder.textContent = String(e); }
      ref.append(line);
      row.append(label, ours, ref);
      root.append(row);
      rows.push({
        cat, latex,
        ours: measure(ours.querySelector(".mf-content")!, ours.querySelector(".bl")!),
        ref: measure(holder, ref.querySelector(".bl")!),
      });
    }
  }
  window.__rows = rows;
  document.body.dataset.done = "1";
});
