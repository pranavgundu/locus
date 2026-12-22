/**
 * Word lists handed to the math editor (`crates/mathfield`).
 *
 * `autoCommands` turns typed letter sequences into LaTeX commands without a
 * backslash (`theta` -> `\theta`, `sqrt` -> `\sqrt{}`); every entry has to be a
 * name the editor knows. `autoOperatorNames` keeps engine function names
 * upright (`sin`, `normaldist`, `derivative`) instead of italic variables.
 * Both replace the editor's built-in defaults, so the standard operator names
 * are repeated here.
 *
 * Both lists match on the longest typed-letter run *suffix*, so a short entry
 * can fire in the middle of a longer word: every exclusion below exists
 * because the entry would corrupt a word the engine needs (`in` inside
 * `indefinite` or `intersections`, `le` inside `length`, `ge` inside
 * `geodist`) or is a word the editor has no symbol for (uppercase
 * Greek letters LaTeX has no command for, `partial`, `nabla`).
 */

/** Greek letters typed without a backslash. `gamma` is excluded (see
 *  `AUTO_COMMANDS`) and so is `chi`: the editor matches these on typed-letter-run
 *  suffixes, so `chi` would fire inside `chisqdist` (`\chi sqdist`); both are
 *  still reachable as `\gamma` / `\chi`. */
const GREEK = [
  "alpha", "beta", "delta", "epsilon", "varepsilon", "zeta", "eta", "theta", "vartheta",
  "iota", "kappa", "lambda", "mu", "nu", "xi", "pi", "varpi", "rho", "varrho", "sigma", "varsigma",
  "tau", "upsilon", "phi", "varphi", "psi", "omega",
  "Gamma", "Delta", "Theta", "Lambda", "Xi", "Pi", "Sigma", "Upsilon", "Phi", "Psi", "Omega",
];

/** Greek letters the engine reads as variables, by its names for them (`\alpha` is `alpha`). */
export const GREEK_VARIABLES = [...GREEK, "gamma", "chi"].filter((name) => !["pi", "varpi", "tau", "theta", "vartheta"].includes(name));

const SYMBOLS = [
  "forall", "exists", "leq", "geq", "neq", "sim",
  "cdot", "times", "div", "pm", "mp", "sqrt",
];

/** Desmos' typing shortcuts: `sum`, `prod` and `int` become Σ, ∏ and ∫ with
 *  empty bounds, `nthroot`/`cbrt` radicals, `infinity` ∞ and `cross` ×. As in
 *  Desmos they fire on the letters wherever they occur, so `integral(` and
 *  `point3(` cannot be typed letter by letter; the keypad's functions panel
 *  inserts those names whole. */
const DESMOS_SHORTCUTS = ["sum", "prod", "int", "nthroot", "cbrt", "infinity", "infty", "cross"];

/** Typed without a backslash. `gamma` is left out on purpose: `gamma(5)` is an
 *  engine call, not the Greek letter. `<=` and `>=` are typed as two chars and
 *  convert on their own; the short word forms (`le`, `ge`, `ne`, `in`, `to`)
 *  would eat the start of engine words like `length` and `indefinite`. */
export const AUTO_COMMANDS = [...GREEK, ...SYMBOLS, ...DESMOS_SHORTCUTS].join(" ");

/**
 * The engine's own function names, kept upright as they are typed.
 *
 * the editor serializes a typed operator name as `\name` when the name is a
 * command LaTeX knows (`\sin`) and as `\operatorname{name}` otherwise
 * (`\operatorname{slopefield}`, which the backend passes through as a plain
 * word). Every entry here that LaTeX also knows therefore has to be a name the
 * backend translates correctly — that rules out extras such as
 * `lg`, `deg`, or `arg`, and rules out `gamma`, which LaTeX knows as the Greek
 * letter the backend reads as a variable rather than the engine's function.
 * `log` is left out so `log10`, `log2`, and `logbase` keep typing as plain
 * words. Underscored engine names use the input wrapper to complete the
 * subscript before the argument list.
 */
const ENGINE_FUNCTIONS = [
  "sin", "cos", "tan", "sec", "csc", "cot", "arcsin", "arccos", "arctan", "asin", "acos", "atan",
  "sinh", "cosh", "tanh", "ln", "exp", "abs", "floor", "ceil", "round", "sign",
  "min", "max", "mod", "mean", "median", "stdev", "variance", "total", "length", "random",
  "integral", "integrate", "derivative", "diff", "antiderivative", "slopefield", "gradient",
  "polar", "polarcoords", "parametricslope", "parametricarea", "arclength",
  "nsolve", "minimize", "maximize", "limit", "iterate", "odesolve", "odepath",
  "vectorfield", "matrix", "vector", "det", "transpose",
  "acsc", "asec", "acot", "arccsc", "arcsec", "arccot",
  "asinh", "acosh", "atanh", "csch", "sech", "coth", "acsch", "asech", "acoth",
  "arcsinh", "arccosh", "arctanh", "arsinh", "arcosh", "artanh", "arcsch", "arsech", "arcoth",
  "erf", "erfc", "cbrt", "trunc", "log10", "logbase", "log2", "real", "imag", "conj",
  "factorial", "product", "stddev", "var", "stdevp", "varp", "unique", "first", "last",
  "pow", "quantile", "quartile", "covariance", "covp", "corr", "spearman", "mad", "stats", "join", "flatten",
  "repeat", "reverse", "cumsum", "zip", "trace", "rank", "rref", "ref", "rows", "columns",
  "inverse", "adjugate", "adj", "eigenvalues", "eigenvectors", "speed", "diag", "identity",
  "rgb", "rgb255", "hsv", "okhsv", "oklab", "oklch", "tone", "midpoint", "distance", "dot",
  "cross", "line", "ray", "segment", "arc", "angle", "directedangle", "anglebisector", "parallel",
  "perpendicular", "intersections", "intersection", "glider", "point3", "circle", "sphere",
  "triangle", "polygon", "area", "perimeter", "vertices", "histogram", "dotplot", "boxplot", "barplot", "qqplot", "residplot", "confband", "predband",
  "center", "radius", "rotate", "translate", "reflect", "dilate", "segments", "angles",
  "directedangles", "coterminal", "supplement", "normaldist", "uniformdist", "tdist", "chisqdist",
  "binomialdist", "poissondist", "geodist", "discretedist", "pdf", "cdf", "inversecdf", "shuffle",
  "ztest", "ttest", "zproptest", "chisqgof", "chisqtest", "gcd", "lcm", "nthroot", "npr", "ncr",
  "range",
];

/** Names with digits (`point3`, `log10`) are passed too: they are never set upright as they
 *  are typed, but they tell the editor that the digit continues the name rather than
 *  starting a subscript, and the backend reads the plain letters as the whole word. */
/** The `a`-prefixed inverse-trig shorthands stay engine words but are not
 *  auto-upright: `a` then `sin` must stay `a\sin`, not merge into `asin`
 *  (Desmos keeps only the `arc` forms for the same reason). */
const SHORTHAND_INVERSES = new Set([
  "asin", "acos", "atan", "acsc", "asec", "acot",
  "asinh", "acosh", "atanh", "acsch", "asech", "acoth",
]);

/** Words Desmos sets upright that are keywords or aliases rather than engine
 *  functions of their own (measured against desmos.com/calculator). */
const DESMOS_WORDS = ["log", "for", "with", "of", "nCr", "nPr", "sort", "count", "cov", "signum", "arg", "width", "height", "inv"];

export const AUTO_OPERATOR_NAMES = [...new Set([...ENGINE_FUNCTIONS, ...DESMOS_WORDS])]
  // A typing shortcut wins over the upright word, as in Desmos (`cbrt` → ∛).
  .filter((name) => name.length >= 2 && !SHORTHAND_INVERSES.has(name) && !DESMOS_SHORTCUTS.includes(name))
  .join(" ");

/** Typed at the end of a sub/superscript, these leave it first, so `x^2+y`, `{x<y^2:1}` and
 *  `x^2≤3` go on at the base's level. */
export const SCRIPT_BREAKS = "+-=<>~,*:;≤≥≠≈−×·÷±→";

/**
 * Engine function names with an underscore in them. the editor has no way to
 * type an identifier like `speed_at` — the `_` starts a subscript and swallows
 * everything typed after it. MathInput suppresses the subscript while the
 * letters match one of these tails and then writes the finished subscript in
 * one step, so `speed_at(` leaves the parentheses outside the subscript and
 * the backend sees `speed_{at}`, which it rejoins into `speed_at`.
 */
export const UNDERSCORED_FUNCTIONS: Record<string, string[]> = {
  speed: ["at"],
  indefinite: ["integral"],
  eigenvectors: ["general"],
};
