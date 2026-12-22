/** Which results read as decimals even while exact fractions are on. An exact fraction answers exact input
 *  (`1/3+1/6`); a statistic, a fitted value, or anything worked out from a decimal (`0.1+0.2`) is a measurement. */
import type { Row } from "../state/model";
import type { FormatSettings } from "./format";

const STATISTIC = /(?<![A-Za-z])(?:mean|median|stdevp?|stddev|varp?|variance|covp?|corr|spearman|mad|quantile|quartile|stats|[a-z]*test|chisqgof|[a-z]*dist)(?![A-Za-z])/;
const DECIMAL = /\.\d/;
const NAME = /\\[A-Za-z]+(?:_\{?\w+\}?)?|[A-Za-z](?:_\{\w+\}|_\w)?/g;
const plain = (name: string) => name.replace(/[{}]/g, "");
/** The names a row uses. Function names spelled out in `\operatorname` are not variables. */
const namesIn = (latex: string) => (latex.replace(/\\operatorname\{[^{}]*\}/g, " ").match(NAME) ?? []).map(plain);
const measured = (latex: string, names: ReadonlySet<string>) =>
  DECIMAL.test(latex) || STATISTIC.test(latex) || (names.size > 0 && namesIn(latex).some((n) => names.has(n)));

const cache = new WeakMap<Row[], ReadonlySet<string>>();

/** Names whose value came from a decimal, a statistic or a fit, directly or through another definition. */
export function measuredNames(rows: Row[]): ReadonlySet<string> {
  const hit = cache.get(rows);
  if (hit) return hit;
  const names = new Set<string>(), definitions: { name: string; body: string }[] = [];
  for (const row of rows) {
    if (row.kind === "table") {
      for (const c of row.columns) if (c.values.some((v) => DECIMAL.test(v))) names.add(plain(c.latex.trim()));
    } else if (row.kind === "expression") {
      const fit = /\\sim(?![A-Za-z])|~/.exec(row.latex);
      if (fit) {
        // Every name on the right of `~` is a fitted parameter or data; `x` and `y` are neither.
        for (const n of namesIn(row.latex.slice(fit.index + fit[0].length))) if (!/^[xyz]$|^\\/.test(n)) names.add(n);
        continue;
      }
      const m = /^\s*(\\?[A-Za-z]+(?:_\{\w+\}|_\w)?)(?:\\left\([^=]*\\right\))?\s*=/.exec(row.latex);
      if (m) definitions.push({ name: plain(m[1]), body: row.latex.slice(m[0].length) + (row.matrix ? row.matrix.cells.flat().join(" ") : "") });
    }
  }
  // Definitions can come in any order, so go round until nothing new turns up.
  for (let grew = true; grew;) {
    grew = false;
    for (const d of definitions) if (!names.has(d.name) && measured(d.body, names)) { names.add(d.name); grew = true; }
  }
  cache.set(rows, names);
  return names;
}

/** The number settings for the result of `source`, a row's LaTeX. */
export function resultFormat<T extends FormatSettings>(source: string, s: T, rows: Row[]): T {
  return s.fractions && measured(source, measuredNames(rows)) ? { ...s, fractions: false } : s;
}
