/** Engine problems said the way someone typing math would want them: what is wrong, a guess at what was
 *  meant, where the engine stopped, and the guide page that covers it. Pure; the row shows the result
 *  (src/components/expressions/Problem.tsx). */
import { didYouMean } from "./suggest";

/** Engine messages, rephrased for someone typing math: no byte offsets, and a hint for the usual slips. */
const HINTS: [RegExp, string, string?][] = [
  [/expected 'in' or '='/, "Give each “for” variable its list, like i=[1...10], separated by commas"],
  [/expected a value/, "Something is missing: an operator needs a value on both sides"],
  [/expected '\)'|expected '\]'|unbalanced|mismatched/i, "A bracket is missing its partner", "trouble/"],
  [/^(sqrt|cbrt|nthroot) expects \d+ argument/i, "Something is missing: the root has nothing under it"],
  [/lower limit must look like/, "The lower limit names what counts and where it starts, like n=1"],
  [/needs lower and upper limits|needs both lower and upper limits/, "Fill in both limits, above and below the sign"],
  [/expected '='/, "Write substitutions as name=value"],
  [/too many operators|exceeded its work limit/, "This is too large to compute", "trouble/"],
];

/** The message for a row or button: the usual slips by hint, anything else with quotes and byte offsets tidied. */
export function prettyError(e: string) {
  const hint = HINTS.find(([re]) => re.test(e));
  if (hint) return hint[1];
  const s = e.replace(/ in graph expression$/, "").replace(/(\b\d+) argument\(s\)/, (_, n) => `${n} value${n === "1" ? "" : "s"} in its brackets`).replace(/ at byte \d+/g, "").replace(/'([^']+)'/g, "“$1”");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

export type Typo = { word: string; suggestion: string; call: boolean };

/** Words with no reason to be flagged: the row's own keywords and joining words. */
const KEYWORDS = new Set(["for", "with", "and", "or", "if", "else", "then", "the", "to", "in"]);

/** Names a row defines (`f(x)=…`, `rate=…`), lower case. */
export function definedNames(latexes: string[]): string[] {
  const names = new Set<string>();
  for (const latex of latexes) {
    const m = /^\s*([A-Za-z](?:_\{[^}]*\}|_\w)?|\\operatorname\{[A-Za-z]+\})(?:\\left\([^=]*\\right\))?\s*=/.exec(latex);
    if (m) names.add(m[1].replace(/\\operatorname\{|[{}\\]/g, ""));
  }
  return [...names];
}

/** Plain letter words of three or more in a row's LaTeX: not commands (`\theta`), not subscripts, not text. */
export function wordsIn(latex: string): { word: string; call: boolean }[] {
  const plain = latex
    .replace(/\\(?:text|mathrm|operatorname)\{([A-Za-z]*)\}/g, " $1 ")
    .replace(/_\{[^}]*\}|_[A-Za-z0-9]/g, " ")
    .replace(/\\[A-Za-z]+/g, " ");
  return [...plain.matchAll(/[A-Za-z]{3,}/g)].map((m) => ({ word: m[0], call: /^\s*(?:\\left)?\(/.test(plain.slice(m.index + m[0].length)) }));
}

/** Misspelled names in a row. `undefinedLetters` are the letters the engine found no value for: a word is
 *  only a typo if it is made of some of them, so `abc` with a, b and c all defined is left alone. */
export function findTypos(latex: string, undefinedLetters: Iterable<string>, defined: string[], catalog: string[]): Typo[] {
  const loose = new Set([...undefinedLetters].map((l) => l.toLowerCase()));
  if (!loose.size) return [];
  const known = new Set([...catalog, ...defined].map((n) => n.toLowerCase()));
  const seen = new Set<string>();
  const out: Typo[] = [];
  for (const { word, call } of wordsIn(latex)) {
    const lower = word.toLowerCase();
    if (seen.has(lower) || known.has(lower) || KEYWORDS.has(lower)) continue;
    seen.add(lower);
    if (![...lower].some((c) => loose.has(c))) continue;
    // The row's own names come first, so they win a tie with the catalog. A short word is usually letters
    // multiplied (`abc` is a*b*c, not `abs`), so it is only a typo for a function when it is called.
    const suggestion = didYouMean(word, call || word.length > 3 ? [...defined, ...catalog] : defined);
    if (suggestion) out.push({ word, suggestion, call });
  }
  return out;
}

export type Problem = { message?: string; typos: Typo[]; byte?: number; guide?: string };

/** Everything a row can say about what went wrong. `undefinedLetters` is the scene row's `missing`. */
export function explain(error: string | null, ctx: { latex: string; undefinedLetters: string[]; defined: string[]; catalog: string[] }): Problem {
  const unknown = error && /^unknown variable '([^']+)'/.exec(error)?.[1];
  const typos = findTypos(ctx.latex, unknown ? [...ctx.undefinedLetters, unknown] : ctx.undefinedLetters, ctx.defined, ctx.catalog);
  if (!error) return { typos };
  const byte = /at byte (\d+)/.exec(error)?.[1];
  const guide = HINTS.find(([re]) => re.test(error))?.[2] ?? (typos.length ? "typing/" : undefined);
  // `sin` alone is not unknown, it is waiting for its argument; a second `=` in a sum's limit
  // (`n=k=1`) reads to the engine as a comparison.
  const name = unknown && ctx.catalog.find((n) => n.toLowerCase() === unknown.toLowerCase());
  if (name) return { message: `“${name}” needs something to work on, like ${name}(x)`, typos, guide };
  if (/\\(?:sum|prod)_\{[^{}=]*=[^{}=]*=/.test(ctx.latex)) return { message: prettyError("lower limit must look like"), typos, guide };
  // A single unknown letter of a mistyped word says little; the suggestion says more.
  const message = typos.length && unknown ? undefined : prettyError(error);
  return { message, typos, byte: byte === undefined ? undefined : Number(byte), guide };
}

/** What a byte offset points at in the engine's source text: the text up to it and from it, shortened to fit a row. */
export function locate(source: string, byte: number, width = 28): { before: string; after: string } | null {
  // Offsets count bytes; the source is almost always ASCII, and a mismatch just shifts the mark.
  const bytes = new TextEncoder().encode(source);
  if (byte > bytes.length) return null;
  const at = new TextDecoder().decode(bytes.slice(0, byte)).length;
  const before = source.slice(0, at), after = source.slice(at);
  return {
    before: before.length > width ? "…" + before.slice(-width) : before,
    after: after.length > width ? after.slice(0, width) + "…" : after,
  };
}
