// Per-keystroke cost of the math editor on large expressions (long lists, sums, piecewise
// definitions): types one character at the end through the real field and waits for layout.
// Needs a dev server: LOCUS_URL=http://127.0.0.1:5410 node scripts/bench/editor.mjs
import { chromium } from "playwright";

const URL = `${process.env.LOCUS_URL || "http://127.0.0.1:5199"}/tests/harness/input.html`;
const list = (n) => `\\left[${Array.from({ length: n }, (_, i) => i + 1).join(",")}\\right]`;
const cases = {
  "list of 50 numbers": list(50),
  "list of 500 numbers": list(500),
  "list of 2000 numbers": list(2000),
  "sum of 200 terms": Array.from({ length: 200 }, (_, i) => `${i + 1}x`).join("+"),
  "piecewise, 20 branches": `\\left\\{${Array.from({ length: 20 }, (_, i) => `x<${i}:x^{${i}}`).join(",")}\\right\\}`,
  "nested fractions, depth 12": Array.from({ length: 12 }).reduce((s) => `\\frac{1+${s}}{2}`, "x"),
};

const browser = await chromium.launch();
const page = await browser.newPage();
for (const [name, latex] of Object.entries(cases)) {
  await page.goto(URL, { timeout: 120_000 }); // a fresh editor for each expression
  await page.waitForSelector(".mf-field");
  await page.locator(".math-field").click();
  const result = await page.evaluate(async (latex) => {
    const field = document.querySelector(".math-field");
    const input = field.querySelector("textarea");
    const handle = window.__locus.handle;
    handle.perform({ latex });
    const nodes = field.querySelectorAll("*").length;
    const html = field.querySelector(".mf-content").innerHTML.length;
    const times = [];
    for (let i = 0; i < 25; i++) {
      const start = performance.now();
      handle.perform({ text: i % 2 ? "1" : "2" });
      field.getBoundingClientRect(); // force layout
      field.querySelector(".mf-caret")?.getBoundingClientRect();
      times.push(performance.now() - start);
      await new Promise((r) => requestAnimationFrame(r));
    }
    void input;
    times.sort((a, b) => a - b);
    return { nodes, html, median: times[12], p90: times[22] };
  }, latex);
  console.log(`${name.padEnd(28)} dom nodes ${String(result.nodes).padStart(6)}  html ${String(result.html).padStart(8)} B  keystroke median ${result.median.toFixed(1)} ms  p90 ${result.p90.toFixed(1)} ms`);
}
await browser.close();
