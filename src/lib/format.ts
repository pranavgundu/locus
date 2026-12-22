/** Human-readable formatting for engine values, coordinates and labels. */
import type { GraphSettings } from "../state/model";
import { extendedReal, type ExtendedReal, type Regression, type Value } from "./types";

const SUPERSCRIPT: Record<string, string> = {
  "-": "⁻", "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶", "7": "⁷", "8": "⁸", "9": "⁹",
};

const superscript = (text: string) => [...text].map((c) => SUPERSCRIPT[c] ?? c).join("");

function formatNumber(n: number, digits = 10): string {
  if (!Number.isFinite(n)) return "undefined";
  if (n === 0) return "0";
  const abs = Math.abs(n);
  if (abs >= 1e12 || abs < 1e-6) {
    const [mantissa, exponent] = n.toExponential(Math.max(0, Math.min(20, Math.floor(digits) - 4))).split("e");
    const m = mantissa.replace(/\.?0+$/, "");
    return `${m}×10${superscript(String(Number(exponent)))}`;
  }
  const fixed = Number(n.toPrecision(Math.max(1, Math.min(21, Math.floor(digits)))));
  return fixed.toString().replace("-", "−");
}

/** `n` as a multiple of π (`−π`, `π/2`, `3π/4`) when it lies within `tolerance` of p·π/q with q ≤ 12, otherwise null. */
export function formatPiMultiple(n: number, tolerance: number): string | null {
  if (!Number.isFinite(n) || !Number.isFinite(tolerance) || tolerance < 0) return null;
  // Ascending q finds each value in lowest terms first.
  for (let q = 1; q <= 12; q++) {
    const p = Math.round((n * q) / Math.PI);
    // Past this size neighbouring doubles are too far apart to tell a multiple of π from any other number.
    if (p === 0 || Math.abs(p) > 10_000 || Math.abs(n - (p * Math.PI) / q) > tolerance) continue;
    const head = Math.abs(p) === 1 ? "π" : `${Math.abs(p)}π`;
    return `${p < 0 ? "−" : ""}${head}${q === 1 ? "" : `/${q}`}`;
  }
  return null;
}

/** A coordinate's identity must not change as pixels cover more world units. */
export function formatKeyCoordinate(n: number, decimals: number, radians: boolean): string {
  const tolerance = Math.min(1e-8, 1e-12 * Math.max(1, Math.abs(n)));
  return (radians && formatPiMultiple(n, tolerance)) || String(Number(n.toFixed(decimals))).replace("-", "−");
}

/** A slider bound as typed: a multiple of π (to double precision) shows as one, so a bound
 *  entered as `2pi` reads 2π instead of 6.2832. `typed` gives the editable form (`2pi`). */
export function formatSliderBound(n: number, s: FormatSettings, typed = false): string {
  const pi = n !== 0 ? formatPiMultiple(n, 4 * Number.EPSILON * Math.abs(n)) : null;
  if (pi) return typed ? pi.replace("−", "-").replace("π", "pi") : pi;
  return typed ? String(n) : num(n, { ...s, fractions: false });
}

/** Label coordinates support significant digits by default or explicit fixed decimals. */
export function formatPointLabel(template: string, point: { x: number; y: number; z?: number }, index: number, digits = 6): string {
  return template.replace(/\{(x|y|z|n)(?::\.(\d{1,2})f)?\}/g, (token, key: "x" | "y" | "z" | "n", decimals?: string) => {
    if (key === "n") return String(index + 1);
    if (key === "z" && point.z === undefined) return token;
    if (decimals !== undefined) {
      const precision = Number(decimals);
      if (precision > 12) return token;
      return point[key]!.toFixed(precision).replace("-", "−");
    }
    return formatNumber(point[key]!, digits);
  });
}

/** p/q with small q when `n` is that fraction to within rounding noise. */
function fraction(n: number): string | null {
  if (Number.isInteger(n)) return null;
  const tolerance = Math.max(1e-12, 2e-15 * Math.abs(n));
  let h0 = 0, h1 = 1, k0 = 1, k1 = 0, x = Math.abs(n);
  for (let i = 0; i < 20; i++) {
    const a = Math.floor(x);
    [h0, h1] = [h1, a * h1 + h0];
    [k0, k1] = [k1, a * k1 + k0];
    // Fractions with denominators up to k lie about 1/k² apart, so a match means something only while the
    // tolerance is far smaller than that: 141421356.3461 is within rounding of many fractions and equal to none.
    if (k1 > 1000 || k1 * k1 * tolerance > 1e-6) return null;
    if (Math.abs(Math.abs(n) - h1 / k1) < tolerance) return k1 === 1 ? null : `${n < 0 ? "−" : ""}${h1}/${k1}`;
    x = 1 / (x - a);
    if (!Number.isFinite(x)) break;
  }
  return null;
}

export type FormatSettings = Pick<GraphSettings, "decimals" | "fractions" | "sciAbove"> & Partial<Pick<GraphSettings, "decimalComma">>;

export function num(n: number, s: FormatSettings): string {
  const text = plainNum(n, s);
  return s.decimalComma ? text.replace(".", ",") : text;
}

function plainNum(n: number, s: FormatSettings): string {
  if (Number.isNaN(n)) return "undefined";
  if (!Number.isFinite(n)) return n > 0 ? "∞" : "−∞";
  if (n === 0) return "0";
  if (s.fractions) { const f = fraction(n); if (f) return f; }
  const abs = Math.abs(n);
  if (abs >= 10 ** s.sciAbove || abs < 10 ** -Math.max(s.decimals + 2, 6)) {
    const [m, e] = n.toExponential(Math.max(0, s.decimals - 1)).split("e");
    return `${m.replace(/\.?0+$/, "").replace("-", "−")}×10${superscript(String(Number(e)))}`;
  }
  const fixed = Number(n.toFixed(s.decimals));
  return (fixed === 0 ? n.toPrecision(2) : String(fixed)).replace("-", "−");
}

/** Items are told apart by `;` once commas mark decimals. */
const separator = (s: FormatSettings) => (s.decimalComma ? "; " : ", ");

export function value(v: Value | null | undefined, s: FormatSettings, depth = 0): string {
  if (!v) return "";
  if (DESCRIBED.has(v.type)) s = { ...s, fractions: false };
  switch (v.type) {
    case "number": return num(extendedReal(v.value as ExtendedReal), s);
    case "bool": return String(v.value);
    case "undefined": return "undefined";
    case "complex": {
      const [re, im] = v.value as [number, number];
      if (!im) return num(re, s);
      const i = Math.abs(im) === 1 ? "i" : `${num(Math.abs(im), s)}i`;
      return re ? `${num(re, s)} ${im < 0 ? "−" : "+"} ${i}` : im < 0 ? `−${i}` : i;
    }
    case "angle": {
      // The engine sends the measure in radians and flags whether the graph is in degrees.
      const a = v.value as { radians: number; degrees: boolean };
      return a.degrees ? `${num((a.radians * 180) / Math.PI, { ...s, fractions: false })}°` : num(a.radians, { ...s, fractions: false });
    }
    case "point": case "point3": return `(${(v.value as number[]).map((n) => num(n, s)).join(separator(s))})`;
    case "list": {
      const items = v.value as Value[];
      if (depth > 1) return "[…]";
      return `[${items.slice(0, 10).map((x) => value(x, s, depth + 1)).join(separator(s))}${items.length > 10 ? `${separator(s)}… ${items.length} items` : ""}]`;
    }
    case "matrix": return `[${(v.value as number[][]).map((r) => r.map((n) => num(n, s)).join(", ")).join("; ")}]`;
    case "distribution": {
      const [[name, params]] = Object.entries(v.value as Record<string, Record<string, number>>);
      const p = Object.entries(params).map(([k, x]) => `${k.replace(/_/g, " ").replace("std dev", "σ").replace("mean", "μ")} ${num(x, s)}`).join(", ");
      return `${name} distribution, ${p}`;
    }
    case "plot": {
      const data = (v.value as { data?: { summary?: Record<string, number> } }).data;
      const q = data?.summary;
      return q ? `Q₁ ${num(q.q1, s)}, median ${num(q.median, s)}, Q₃ ${num(q.q3, s)}` : "";
    }
    case "inference": {
      const r = v.value as { test: string; score: number; p_value: number; degrees_freedom?: number; estimate: number; confidence_interval?: { level: number; lower: number; upper: number } };
      const name = r.test === "welch_t" || r.test === "t" ? "t" : r.test === "z" || r.test === "zprop" ? "z" : "χ²";
      const ci = r.confidence_interval;
      const df = r.degrees_freedom != null ? `, df ${num(r.degrees_freedom, s)}` : "";
      return `${name} = ${num(r.score, s)}, p = ${num(r.p_value, s)}${df}${ci ? `, ${Math.round(ci.level * 100)}% CI [${num(ci.lower, s)}, ${num(ci.upper, s)}]` : ""}`;
    }
    case "stats": {
      const r = v.value as Record<string, number>;
      return `n ${r.count}, mean ${num(r.mean, s)}, median ${num(r.median, s)}, s ${num(r.std_dev_sample, s)}, min ${num(r.min, s)}, Q₁ ${num(r.q1, s)}, Q₃ ${num(r.q3, s)}, max ${num(r.max, s)}`;
    }
    default: return v.type.replace(/_/g, " ");
  }
}

/** Value kinds that read as a description rather than `= value`: summaries, tests and distributions, always in decimals. */
export const DESCRIBED = new Set(["distribution", "plot", "inference", "stats"]);

const GREEK: Record<string, string> = {
  alpha: "α", beta: "β", gamma: "γ", delta: "δ", epsilon: "ε", zeta: "ζ", eta: "η", theta: "θ", iota: "ι", kappa: "κ",
  lambda: "λ", mu: "μ", nu: "ν", xi: "ξ", rho: "ρ", sigma: "σ", tau: "τ", phi: "φ", chi: "χ", psi: "ψ", omega: "ω",
  Gamma: "Γ", Delta: "Δ", Theta: "Θ", Lambda: "Λ", Pi: "Π", Sigma: "Σ", Phi: "Φ", Psi: "Ψ", Omega: "Ω",
};

/** An engine identifier like `a_1` or `theta_2` split into its base glyph and subscript. */
export function variable(name: string): { base: string; sub?: string; greek: boolean } {
  const [head, ...rest] = name.split("_");
  const sub = rest.join("_");
  const greek = head in GREEK;
  return { base: greek ? GREEK[head] : head, sub: sub || undefined, greek };
}

export function regression(r: Regression, s: FormatSettings): { params: { name: string; value: string }[]; fit: { label: string; value: string } } {
  const plain = { ...s, fractions: false };
  return {
    params: r.parameters.map((p) => ({ name: p.name, value: p.value === null ? "undefined" : num(p.value, plain) })),
    fit: typeof r.correlation_r === "number" ? { label: "r", value: num(r.correlation_r, plain) } : { label: "R²", value: num(r.r_squared, plain) },
  };
}
