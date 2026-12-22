/** Engine problems said the way someone typing math would want them: what is wrong, a guess at what was
 *  meant, where the engine stopped, and the guide page that covers it. Pure; the row shows the result
 *  (src/components/expressions/Problem.tsx). */
import { didYouMean } from "./suggest";
import { humanizeError } from "./errors";
import { GREEK_VARIABLES } from "./words";

/** Engine messages, rephrased for someone typing math: no byte offsets, and a hint for the usual slips. */
const HINTS: [RegExp, string, string?][] = [
  [/expected 'in' or '='/i, "Give each “for” variable its list, like i=[1...10], separated by commas"],
  [/expected end of expression/i, "Locus cannot read on from here: look for an extra bracket or a missing operator", "trouble/"],
  [/expected a value/i, "Something is missing: an operator needs a value on both sides"],
  [/expected '\)'|expected '\]'|unbalanced|mismatched/i, "A bracket is missing its partner", "trouble/"],
  [/^(sqrt|cbrt|nthroot) expects \d+ argument/i, "Something is missing: the root has nothing under it"],
  [/expected '='/i, "Write substitutions as name=value"],
  [/too many operators|exceeded its work limit/i, "This is too large to compute", "trouble/"],
];

/** The message for a row or button: the usual slips by hint, anything else with quotes and byte offsets tidied. */
export function prettyError(e: string): string {
  const field = COLOR_FIELD.exec(e);
  if (field) return `Color field: ${prettyError(e.slice(field[0].length))}`;
  const hint = HINTS.find(([re]) => re.test(e));
  if (hint) return hint[1];
  return humanizeError(e.replace(/ in graph expression$/, "").replace(/(\b\d+) argument(?:\(s\)|s)?/, (_, n) => `${n} value${n === "1" ? "" : "s"} in its brackets`).replace(/ at byte \d+/g, "")).replace(/'([^']+)'/g, "“$1”");
}

/** How the engine marks a mistake in a row's Color field rather than in the row itself. */
const COLOR_FIELD = /^color field:\s*/i;
/** The Color field's own mistake, said without the prefix, for under the field. */
export const colorFieldError = (error: string | undefined | null) => (error && COLOR_FIELD.test(error) ? prettyError(error.replace(COLOR_FIELD, "")) : null);

/** Whether a name with no value can be given one by a slider. The plotting variables cannot, nor can a function's name. */
function canSlide(name: string) {
  const base = /^([A-Za-z]+)(?:_\w+)?$/.exec(name)?.[1];
  return !!base && (base.length === 1 || GREEK_VARIABLES.includes(base)) && !["x", "y", "z", "t", "r"].includes(name);
}

/** What the engine says is wrong with a row. Letters without a value are an offer to add sliders, not an error;
 *  any other name without a value is one, even when the engine reports no error for it. */
export function rowError(row: { error?: string | null; missing?: string[] | null } | undefined): string | null {
  const missing = row?.missing ?? [];
  const stuck = missing.find((name) => !canSlide(name));
  if (stuck) return `unknown variable '${stuck}'`;
  return missing.length ? null : row?.error ?? null;
}

/** The names to offer sliders for, leaving out letters that only spell a misspelled function (`average(…)`). */
export function sliderOffers(missing: string[], latex: string, typos: Typo[]): string[] {
  const rest = typos.filter((t) => t.call).reduce((s, t) => s.replaceAll(t.word, " "), latex);
  return missing.filter((name) => canSlide(name) && (name.length > 1 || rest === latex || hasLetter(rest, name)));
}
const hasLetter = (latex: string, letter: string) => latex.replace(/\\operatorname\{[^{}]*\}|\\[A-Za-z]+|_\{[^}]*\}|_\w/g, " ").includes(letter);

/** An engine name as LaTeX: `alpha_1` is `\alpha_{1}`. */
export function nameLatex(name: string): string {
  const [base, ...sub] = name.split("_");
  return `${base.length > 1 ? "\\" : ""}${base}${sub.length ? `_{${sub.join("")}}` : ""}`;
}

/** The engine refuses a definition of one of its own names, such as `e=2`; a slider for it would change nothing. */
export const definesBuiltIn = (error: string | null) => !!error && /^'[^']+' is a built-in/.test(error);
/** The name a row defines a second time. */
export const definedTwice = (error: string | null) => (error && /^'([^']+)' is already defined in another row$/.exec(error)?.[1]) || null;

export type Typo = { word: string; suggestion: string; call: boolean };

/** What people call a function that Locus knows by another name, where the nearest spelling would mislead (`avg` is one letter from `arg`). */
const ALIASES: Record<string, string> = { avg: "mean", average: "mean" };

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
    const alias = call ? catalog.find((n) => n === ALIASES[lower]) : undefined;
    const suggestion = alias ?? didYouMean(word, call || word.length > 3 ? [...defined, ...catalog] : defined);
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
  if (name && new RegExp(`^\\s*(?:\\\\operatorname\\{${name}\\}|\\\\?${name})\\s*=`, "i").test(ctx.latex)) {
    return { message: `“${name}” is a built-in function. Choose another name`, typos, guide };
  }
  // The caret stays in an exponent or a base until → leaves it, so its brackets are easily typed inside.
  if (name && new RegExp(`${name}\\}?\\^\\{[^{}]*\\\\left\\(`, "i").test(ctx.latex)) {
    return { message: `“${name}” has nothing to work on: its brackets are in the exponent. Press → to leave the exponent before typing them`, typos, guide };
  }
  if (/expected a value/i.test(error) && /\\log_\{[^{}]*\\left\(/.test(ctx.latex)) {
    return { message: "The logarithm has nothing to work on: its brackets are in the base. Press → to leave the base before typing them", typos, guide };
  }
  if (name) return { message: `“${name}” needs something to work on, like ${name}(x)`, typos, guide };
  if (/\\(?:sum|prod)_\{[^{}=]*=[^{}=]*=/.test(ctx.latex)) return { message: "The lower limit names what counts and where it starts, like n=1", typos, guide };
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

/** Whether the engine's text still reads like what was typed. Some templates are rewritten (`\log_{2}` to `logbase(…)`, a sum
 *  to `sum(…)` with its limits last), and a mark inside that would point at something nobody typed. */
export const readsAsTyped = (source: string, latex: string) =>
  !/\\(?:sum|prod|int)(?![A-Za-z])/.test(latex) && (source.match(/[A-Za-z]{3,}/g) ?? []).every((word) => latex.includes(word));
