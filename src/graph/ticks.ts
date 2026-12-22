type TickStep = { step: number; pi: boolean };

/** A typed tick step: `2`, `0.5`, `pi`, `pi/2`, `2pi`, `π/4`. Blank or invalid means automatic. */
export function parseTickStep(text: string | undefined): TickStep | null {
  const m = /^(?:((?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?)\s*)?(?:(\*)?\s*(pi|π))?\s*(?:\/\s*(\d*\.?\d+))?$/i.exec((text ?? "").trim());
  if (!m || (!m[1] && (!m[3] || m[2]))) return null;
  const step = (m[1] ? Number(m[1]) : 1) * (m[3] ? Math.PI : 1) / (m[4] ? Number(m[4]) : 1);
  return step > 0 && Number.isFinite(step) ? { step, pi: !!m[3] } : null;
}

/** Whether a typed step leaves room between gridlines, rather than crowding the axis into a solid band of lines. */
export const tickStepFits = (step: number, unitsPerPixel: number) => step / unitsPerPixel >= 8;

/** Major step from {1, 2, 5}×10ⁿ giving roughly `target` pixels between gridlines; minors divide it. */
export function gridStep(unitsPerPixel: number, target = 90, fixed?: TickStep | null): { major: number; minor: number; pi?: boolean } {
  if (fixed && tickStepFits(fixed.step, unitsPerPixel)) {
    const pow = 10 ** Math.floor(Math.log10(fixed.step));
    return { major: fixed.step, minor: fixed.step / (Math.round(fixed.step / pow) === 2 ? 4 : 5), pi: fixed.pi };
  }
  const raw = unitsPerPixel * target;
  const pow = 10 ** Math.floor(Math.log10(raw));
  const m = raw / pow;
  const mult = m < 1.5 ? 1 : m < 3.5 ? 2 : m < 7.5 ? 5 : 10;
  const major = mult * pow;
  return { major, minor: major / (mult === 2 ? 4 : 5) };
}

/** Bound the loop by a small counter: huge world coordinates can make k++
 * leave a floating-point tick index unchanged forever. */
export function gridValues(lo: number, hi: number, step: number): number[] {
  if (![lo, hi, step].every(Number.isFinite) || !(step > 0) || hi < lo) return [];
  const indexTolerance = (index: number) => Math.min(0.25, Math.abs(index) * 2 * Number.EPSILON);
  const lowIndex = lo / step, highIndex = hi / step;
  const first = Math.ceil(lowIndex - indexTolerance(lowIndex)), last = Math.floor(highIndex + indexTolerance(highIndex));
  if (!Number.isFinite(first) || !Number.isFinite(last)) return [];
  const count = Math.min(10_000, Math.max(0, last - first + 1));
  const values: number[] = [];
  for (let i = 0; i < count; i++) {
    const tick = (first + i) * step;
    const tolerance = Math.min(step / 4, Math.abs(tick) * 2 * Number.EPSILON);
    const value = tick < lo && lo - tick <= tolerance ? lo : tick > hi && tick - hi <= tolerance ? hi : tick;
    if (value >= lo && value <= hi && (values.length === 0 || value > values[values.length - 1])) values.push(value === 0 ? 0 : value);
  }
  return values;
}

const SUP: Record<string, string> = { "-": "⁻", "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶", "7": "⁷", "8": "⁸", "9": "⁹" };

/** Tick label typeset like the rest of the page: true minus, ×10ⁿ for extremes. */
export function tickLabel(value: number, step: number, pi = false): string {
  if (Math.abs(value) < step * 1e-9) return "0";
  if (pi) return piLabel(value / Math.PI);
  const abs = Math.abs(value);
  if (abs >= 1e6 || abs < 1e-4) {
    const [m, e] = value.toExponential(Math.max(0, -Math.floor(Math.log10(step / abs)) )).split("e");
    const mant = m.replace(/\.?0+$/, "");
    return `${mant === "1" ? "" : mant === "-1" ? "−" : mant.replace("-", "−") + "×"}10${String(Number(e)).split("").map((c) => SUP[c]).join("")}`;
  }
  // Enough places to show the step exactly (0.25 needs two), not just its leading digit.
  let digits = Math.max(0, -Math.floor(Math.log10(step) + 1e-9));
  while (digits < 8 && Math.abs(step * 10 ** digits - Math.round(step * 10 ** digits)) > 1e-7 * step * 10 ** digits) digits++;
  return value.toFixed(digits).replace("-", "−");
}

/** A coordinate read off a curve: `decimals` places, or as many as it takes to tell neighbouring pixels
 *  (`unitsPerPixel` apart) from each other; a very small or very large value in powers of ten. */
export function traceNumber(value: number, unitsPerPixel: number, decimals: number): string {
  if (!Number.isFinite(value)) return "undefined";
  const places = unitsPerPixel > 0 ? Math.max(decimals, Math.ceil(-Math.log10(unitsPerPixel))) : decimals;
  const abs = Math.abs(value);
  if (abs < 0.5 * 10 ** -places) return "0";
  if (abs < 1e-4 && places > 4 || abs >= 1e12) {
    const exponent = Math.floor(Math.log10(abs));
    const [m, e] = value.toExponential(Math.max(0, Math.min(12, abs < 1 ? places + exponent : Math.max(decimals, exponent - Math.ceil(Math.log10(unitsPerPixel)))))).split("e");
    return `${m.replace(/(\.\d*?)0+$/, "$1").replace(/\.$/, "").replace("-", "−")}×10${String(Number(e)).split("").map((c) => SUP[c]).join("")}`;
  }
  return String(Number(value.toFixed(Math.min(20, places)))).replace("-", "−");
}

/** A multiple of pi as a fraction: π, π/2, −3π/4. */
function piLabel(k: number): string {
  for (let d = 1; d <= 12; d++) {
    const n = Math.round(k * d);
    if (Math.abs(k * d - n) > 1e-9) continue;
    const g = (a: number, b: number): number => (b ? g(b, a % b) : a);
    const c = g(Math.abs(n), d), num = n / c, den = d / c, sign = num < 0 ? "−" : "";
    const top = Math.abs(num) === 1 ? "π" : `${Math.abs(num)}π`;
    return `${sign}${top}${den > 1 ? `/${den}` : ""}`;
  }
  return `${k.toFixed(3).replace("-", "−")}π`;
}
