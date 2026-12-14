/** Renders a spread of expressions with the static renderer, for eyeballing the stylesheet. */
import { ready, renderStatic } from "../../src/mathfield";
import { Field } from "../../src/mathfield/pkg/mathfield_wasm.js";
import { AUTO_COMMANDS, AUTO_OPERATOR_NAMES } from "../../src/lib/math-words";
import "../../src/mathfield/editor.css";

const SAMPLES = [
  "x^2+y^2=r^2", "\\frac{a}{b}+\\frac{1}{2}", "\\frac{x^2+1}{\\sqrt{x}-3}", "\\sqrt{x^2+1}", "\\sqrt[3]{x}",
  "\\sum_{n=1}^{\\infty}\\frac{1}{n^2}", "\\int_0^1 x^2\\,dx", "\\prod_{k=1}^{n}k", "\\left(\\frac{a}{b}\\right)^2",
  "\\left[x^2\\right]+\\left\\{y\\right\\}+\\left|z\\right|", "\\sin(x)+\\cos^2(x)", "x_1+x_{12}^2", "\\alpha+\\beta\\cdot\\pi",
  "a\\le b\\ge c\\ne d", "\\frac{\\frac{1}{2}}{\\frac{3}{4}}", "e^{x^{2}}", "\\left(\\frac{\\frac{a}{b}}{c}\\right)",
  "y=\\left\\{x<0:\\ 1,\\ x\\ge 0:\\ 2\\right\\}", "\\ln(x)\\to\\infty", "f(x)=\\sqrt{\\frac{x}{2}}",
];
ready.then(() => {
  const root = document.getElementById("root")!;
  const params = new URLSearchParams(location.search);
  const only = params.get("only")?.split(";");
  const sizes = params.get("size") ? [Number(params.get("size"))] : [22, 44];
  for (const size of sizes) {
    const grid = document.createElement("div");
    grid.style.cssText = "display:grid;grid-template-columns:repeat(3,1fr);gap:12px 24px;margin-bottom:24px";
    for (const latex of only ?? SAMPLES) {
      const cell = document.createElement("div");
      cell.className = "math-field mf-field";
      cell.style.cssText = `font:${size}px/1.4 "Latin Modern";border-bottom:1px dotted #ccc;padding:6px 2px`;
      cell.innerHTML = `<span class="mf-content">${renderStatic(latex)}</span>`;
      grid.append(cell);
    }
    root.append(grid);
  }
  document.body.dataset.done = "1";
});

/** `?edit=1`: fields driven by typing and keys, drawn with the caret on, to check editing states. */
const SCRIPTS: string[] = [
  "x^2|", "a/b|", "a/|", "a/b|<", "sqrt|", "x^|", "x_1|", "|", "1+2|<<<", "(a/b|", "sum|", "int|", "x^2+3y|*<<<<<S", "pi*2|", "-3,4|", "sin(x)|",
  "(x+1)^2|", "sqrt(x)/3|", "a/b+c/d|U",
];
if (new URLSearchParams(location.search).get("edit")) {
  ready.then(() => {
    const root = document.getElementById("root")!;
    root.innerHTML = "";
    const style = document.createElement("style");
    style.textContent = ".mf-caret{border-left-color:#06c!important}";
    document.head.append(style);
    const grid = document.createElement("div");
    grid.style.cssText = "display:grid;grid-template-columns:repeat(4,1fr);gap:12px 24px";
    for (const script of SCRIPTS) {
      const field = new Field();
      field.setWords(AUTO_COMMANDS, AUTO_OPERATOR_NAMES);
      field.setBehavior(true, true, "+-=<>~,*", false);
      for (const c of script.replace("|", "")) {
        if (c === "<") field.key("Left", false, false);
        else if (c === "S") field.key("Left", true, false);
        else if (c === "U") field.key("Up", false, false);
        else field.typeText(c);
      }
      const cell = document.createElement("div");
      cell.className = "math-field mf-field mf-focused";
      cell.style.cssText = 'font:44px/1.4 "Latin Modern";border-bottom:1px dotted #ccc;padding:6px 2px;position:relative';
      cell.innerHTML = `<span class="mf-content">${field.html(true)}</span><small style="position:absolute;right:0;top:0;font:10px monospace;color:#999">${script}</small>`;
      grid.append(cell);
    }
    root.append(grid);
    document.body.dataset.done = "1";
  });
}
