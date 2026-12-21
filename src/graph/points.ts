/** Helpers for dragging points whose coordinates are literals or slider variables. */

/** Split `\left(A,B\right)` (optionally `P=\left(A,B\right)`) into its two top-level components. */
export function pointParts(latex: string): { prefix: string; x: string; y: string } | null {
  const m = /^((?:[A-Za-z](?:_\{?\w+\}?)?)=)?\\left\((.*)\\right\)$/.exec(latex.trim());
  if (!m) return null;
  const body = m[2];
  let depth = 0;
  for (let i = 0; i < body.length; i++) {
    if (body.startsWith("\\left", i)) { depth++; i += 4; continue; }
    if (body.startsWith("\\right", i)) { depth--; i += 5; continue; }
    const c = body[i];
    if (c === "{") depth++;
    else if (c === "}") depth--;
    else if (c === "," && depth === 0) {
      const x = body.slice(0, i), y = body.slice(i + 1);
      return y.includes(",") && depth === 0 && splitsAgain(y) ? null : { prefix: m[1] ?? "", x, y };
    }
  }
  return null;
}
function splitsAgain(s: string) {
  let depth = 0;
  for (let i = 0; i < s.length; i++) {
    if (s.startsWith("\\left", i)) { depth++; i += 4; continue; }
    if (s.startsWith("\\right", i)) { depth--; i += 5; continue; }
    if (s[i] === "{") depth++;
    else if (s[i] === "}") depth--;
    else if (s[i] === "," && depth === 0) return true;
  }
  return false;
}

const NUMBER = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/;
export const isNumber = (s: string) => NUMBER.test(s.trim()) && Number.isFinite(Number(s));

/** Slider assignment `a=1.5` → name and value. */
export function sliderParts(latex: string, decimalComma = false): { name: string; value: number } | null {
  const m = /^([A-Za-z](?:_\{?[A-Za-z0-9]+\}?)?|\\[A-Za-z]+(?:_\{?[A-Za-z0-9]+\}?)?)\s*=\s*(.+)$/.exec(latex.trim());
  if (!m) return null;
  const value = decimalComma ? m[2].replace(/^([+-]?\d+),(\d+)$/, "$1.$2") : m[2];
  return isNumber(value) ? { name: m[1], value: Number(value) } : null;
}

/** Round to the precision one screen pixel represents, so dragged values stay readable. */
export function roundTo(value: number, unitsPerPixel: number): string {
  const digits = Math.max(0, Math.min(10, -Math.floor(Math.log10(unitsPerPixel * 2))));
  const s = value.toFixed(digits);
  if (Number(s) === 0) return "0";
  return /\./.test(s) ? s.replace(/\.?0+$/, "") || "0" : s;
}
