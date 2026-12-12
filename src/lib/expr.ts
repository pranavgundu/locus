export const normalizeNumericSymbols = (text: string) =>
  text.replace(/−/g, "-").replace(/[×·]/g, "*").replace(/÷/g, "/").trim();

/** Plain-text numeric expressions for bound fields: `2pi`, `-3/2`, `sqrt(2)+1`, `2a` (with variables in scope). */
const FUNCTIONS: Record<string, (x: number) => number> = {
  sqrt: Math.sqrt, cbrt: Math.cbrt, abs: Math.abs, exp: Math.exp, ln: Math.log, log: Math.log10,
  sin: Math.sin, cos: Math.cos, tan: Math.tan, asin: Math.asin, acos: Math.acos, atan: Math.atan,
  sinh: Math.sinh, cosh: Math.cosh, tanh: Math.tanh, floor: Math.floor, ceil: Math.ceil, round: Math.round,
};
const CONSTANTS: Record<string, number> = { pi: Math.PI, π: Math.PI, e: Math.E, tau: 2 * Math.PI, τ: 2 * Math.PI };

/** Evaluates `text` to a finite number, or returns null if it is blank, malformed or not finite. */
export function evaluateExpression(text: string, scope: Record<string, number> = {}): number | null {
  const src = normalizeNumericSymbols(text).replace(
    /\\(pi|cdot|left|right)(?![A-Za-z])/g,
    (_, command) => command === "pi" ? "pi" : command === "cdot" ? "*" : "",
  );
  let i = 0;
  const peek = () => { while (src[i] !== undefined && /\s/.test(src[i])) i++; return src[i]; };
  const fail = (): never => { throw new Error("bad expression"); };
  const number = (): number => {
    const m = /^(\d+\.?\d*|\.\d+)(e[+-]?\d+)?/i.exec(src.slice(i));
    if (!m) return fail();
    // `2e` is 2·e, not an unfinished exponent.
    i += m[0].length;
    return Number(m[0]);
  };
  const primary = (): number => {
    const c = peek();
    if (c === "(") { i++; const v = sum(); if (peek() !== ")") fail(); i++; return v; }
    if (c === "|") { i++; const v = sum(); if (peek() !== "|") fail(); i++; return Math.abs(v); }
    if (c !== undefined && /[\d.]/.test(c)) return number();
    const m = /^[A-Za-zπτ]+(?:_\{?\w+\}?)?/.exec(src.slice(i));
    if (!m) return fail();
    const name = m[0];
    if (name in scope) { i += name.length; return scope[name]; }
    const fn = FUNCTIONS[name];
    if (fn) { i += name.length; if (peek() !== "(") fail(); return fn(primary()); }
    if (name in CONSTANTS) { i += name.length; return CONSTANTS[name]; }
    // Split a run of letters like `pi` or `ab` into known names (implicit multiplication).
    for (let n = name.length - 1; n > 0; n--) {
      const head = name.slice(0, n);
      if (head in scope || head in CONSTANTS) { i += n; return scope[head] ?? CONSTANTS[head]; }
    }
    return fail();
  };
  const power = (): number => {
    const base = primary();
    if (peek() === "^") { i++; return base ** unary(); }
    return base;
  };
  const unary = (): number => {
    const c = peek();
    if (c === "-") { i++; return -unary(); }
    if (c === "+") { i++; return unary(); }
    return power();
  };
  const product = (): number => {
    let v = unary();
    for (;;) {
      const c = peek();
      if (c === "*") { i++; v *= unary(); }
      else if (c === "/") { i++; v /= unary(); }
      else if (c !== undefined && /[\d.A-Za-zπτ(|]/.test(c) && c !== "|") v *= power(); // implicit multiplication: 2pi, 3(x+1)
      else return v;
    }
  };
  const sum = (): number => {
    let v = product();
    for (;;) {
      const c = peek();
      if (c === "+") { i++; v += product(); }
      else if (c === "-") { i++; v -= product(); }
      else return v;
    }
  };
  if (!src) return null;
  try {
    const v = sum();
    return peek() === undefined && Number.isFinite(v) ? v : null;
  } catch { return null; }
}

/**
 * The base case Desmos offers to add under a recursive definition such as
 * `f(n)=f(n-1)+2`: `f(1)=1`, ready to edit. Null when the row is not recursive,
 * already states its base cases inside (`g(n)={n=1:1, g(n-1)+…}`), or another
 * row already gives `f` a value at a number.
 */
export function missingBaseCase(latex: string, others: readonly string[] | (() => readonly string[])): string | null {
  const head = /^\s*([A-Za-z])\\left\(\s*([A-Za-z])\s*\\right\)\s*=(.*)$/s.exec(latex);
  if (!head) return null;
  const [, f, n, body] = head;
  if (!new RegExp(`(^|[^A-Za-z\\\\])${f}\\\\left\\(\\s*${n}\\s*-`).test(body)) return null;
  if (new RegExp(`(^|[^A-Za-z\\\\])${n}\\s*=`).test(body)) return null;
  // The other rows are gathered only now, for a row that is recursive: callers run this
  // for every row on every store change, so the common case must not touch them.
  const base = new RegExp(`^\\s*${f}\\\\left\\(\\s*-?\\d+(\\.\\d+)?\\s*\\\\right\\)\\s*=`);
  if ((typeof others === "function" ? others() : others).some((o) => base.test(o))) return null;
  return `${f}\\left(1\\right)=1`;
}
