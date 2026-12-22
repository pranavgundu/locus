/**
 * The engine reports problems in its own terms, some of them LaTeX ("\sum needs lower and
 * upper limits"). People typing into the editor never see or write LaTeX, so say the same
 * thing in the words of the thing on screen.
 */
const NAMES: Record<string, string> = { sum: "sum", prod: "product", int: "integral" };
const word = (name: string) => NAMES[name] ?? name;

export function humanizeError(message: string): string {
  let m = /^\\(\w+) needs lower and upper limits$/.exec(message);
  if (m) return `Give the ${word(m[1])} a lower and an upper limit, like n=1 and 10.`;
  m = /^\\(\w+) lower limit must look like n=1$/.exec(message);
  if (m) return `The lower limit of the ${word(m[1])} must look like n=1.`;
  m = /^\\(\w+) is missing its body$/.exec(message);
  if (m) return `Type what the ${word(m[1])} adds up after its limits.`;
  if (message === "integral is missing its differential, e.g. dx") return "An integral needs its variable at the end, like dx.";
  if (message === "integral needs both lower and upper limits") return "Give the integral both limits, or neither.";
  if (message === "missing LaTeX argument") return "Something is missing after an operator.";
  if (message === "unclosed LaTeX brace") return "A bracket was opened but never closed.";
  m = /^unsupported LaTeX command '\\(\w+)'$/.exec(message);
  if (m) return `“${m[1]}” isn't supported.`;
  m = /^unsupported LaTeX environment '(.+)'$/.exec(message);
  if (m) return `“${m[1]}” isn't supported.`;
  if (message === "subscripts must contain only letters and digits") return "Subscripts can only hold letters and digits.";
  // Anything else: no backslashes, and a capital to start the sentence.
  const plain = message.replace(/\\([A-Za-z]+)/g, "$1").replace(/\bLaTeX\b/g, "").replace(/\s{2,}/g, " ").trim();
  // A name keeps its own case: `f` and `F` are different functions.
  if (/^[A-Za-z]\w* (?:expects|is already defined)\b/.test(plain)) return plain;
  return plain.charAt(0).toUpperCase() + plain.slice(1);
}
