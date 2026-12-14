/**
 * Typesets every expression in the corpus twice, with the mathfield and with KaTeX (a LaTeX
 * implementation, used here only as a reference), side by side, each on a baseline marker
 * (`.bl`). `?cat=signs&from=0&to=40&size=36` picks rows; `scripts/check/mathfield-vs-katex.mjs`
 * screenshots the page and measures the ink of both sides.
 */
import katex from "katex";
import "katex/dist/katex.min.css";
import { ready, renderStatic } from "../../src/mathfield";
import "../../src/mathfield/editor.css";
import { CORPUS as BASE } from "./mathfield-corpus";
import { CORPUS2 } from "./mathfield-corpus2";
const CORPUS: Record<string, string[]> = { ...BASE, ...CORPUS2 };

const SIZE = Number(new URLSearchParams(location.search).get("size") ?? 36);

ready.then(async () => {
  await document.fonts.ready;
  const params = new URLSearchParams(location.search);
  const cats = params.get("cat") ? [params.get("cat")!] : Object.keys(CORPUS);
  const root = document.getElementById("root")!;
  const style = document.createElement("style");
  style.textContent = `.cmp{display:grid;grid-template-columns:230px 1fr 1fr;gap:0 16px;align-items:baseline;border-bottom:1px dotted #ccc;padding:14px 0}
  .cmp small{font:10px monospace;color:#888;word-break:break-all}.cell{font-size:${SIZE}px;line-height:1.25;white-space:nowrap;min-height:50px}
  .cell .katex-display{display:inline-block;margin:0}.cell .katex{font-size:1em}.cell.mf-field{overflow:visible}.bl{display:inline-block;width:0;height:0}.line{display:inline-block}`;
  document.head.append(style);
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
      ours.style.fontSize = `${SIZE}px`;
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
    }
  }
  document.body.dataset.done = "1";
});
