/** The engine's function list (crates/core/src/expression/signatures.rs), fetched once. The palette,
 *  the suggestions under the editor and the error hints all read it from here, so there is no
 *  second list to keep in step. */
import { engine } from "../engine/backend";
import { AUTO_COMMANDS } from "./words";

export type FunctionInfo = { name: string; signature: string; description: string };

let catalog: FunctionInfo[] = [];
let loading: Promise<FunctionInfo[]> | null = null;
const listeners = new Set<() => void>();

export const functionCatalog = () => catalog;
export function setCatalog(list: FunctionInfo[]) {
  catalog = list;
  listeners.forEach((l) => l());
}
export function onCatalog(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

/** Ask the engine once; a failed request may be retried by the next caller. */
export function loadCatalog(): Promise<FunctionInfo[]> {
  if (catalog.length) return Promise.resolve(catalog);
  loading ??= engine<FunctionInfo[]>({ operation: "catalog" })
    .then((list) => { setCatalog(list); return list; })
    .finally(() => { loading = null; });
  return loading;
}

/** The arguments of a signature, split at top-level commas: `round(x, [digits])` gives `["x", "[digits]"]`. */
export function signatureArgs(signature: string): string[] {
  const open = signature.indexOf("("), body = signature.slice(open + 1, signature.lastIndexOf(")"));
  const parts: string[] = [];
  let depth = 0, start = 0;
  for (let i = 0; i < body.length; i++) {
    const c = body[i];
    if (c === "(" || c === "[") depth++;
    else if (c === ")" || c === "]") depth--;
    else if (c === "," && depth === 0) { parts.push(body.slice(start, i).trim()); start = i + 1; }
  }
  const last = body.slice(start).trim();
  if (last) parts.push(last);
  return parts;
}

/** How many arguments a call must have: the ones not in `[brackets]`, and `...` counts once. */
export const requiredArgs = (signature: string) => signatureArgs(signature).filter((a) => !a.startsWith("[") && a !== "...").length;

/** Which argument the caret is in, given the text of the call so far (`atan2(1,` is argument 1). */
export function argumentIndex(typedAfterParen: string): number {
  let depth = 0, index = 0;
  for (const c of typedAfterParen) {
    if (c === "(" || c === "[" || c === "{") depth++;
    else if (c === ")" || c === "]" || c === "}") depth--;
    else if (c === "," && depth === 0) index++;
  }
  return index;
}

/** Functions whose name holds a typing shortcut (`integral` holds `int`) are inserted whole, as the keypad does. */
const SHORTCUTS = AUTO_COMMANDS.split(" ").filter((w) => w.length >= 3);
export const insertsWhole = (name: string) => SHORTCUTS.some((w) => (w !== name || name === "cross") && name.includes(w));

/** Palette ranking: a name that starts with the query beats one that contains it, which beats a
 *  match in the description. Several words may be anywhere, each on its own (`std dev`, `sin x`), after
 *  any match of the whole phrase. Aliases share a description, so ties go to the shorter name. */
export function searchFunctions(query: string, list: FunctionInfo[] = catalog, limit = Infinity): FunctionInfo[] {
  const q = query.trim().toLowerCase().replace(/\(.*$/, "");
  if (!q) return list.slice(0, limit);
  const words = q.split(/\s+/);
  const scored: [number, FunctionInfo][] = [];
  for (const info of list) {
    const name = info.name.toLowerCase();
    const score = name === q ? 0 : name.startsWith(q) ? 1 : name.includes(q) ? 2 : info.description.toLowerCase().includes(q) ? 3
      : words.length === 1 ? -1 : words.every((w) => name.includes(w)) ? 4 : words.every((w) => `${info.signature} ${info.description}`.toLowerCase().includes(w)) ? 5 : -1;
    if (score >= 0) scored.push([score, info]);
  }
  return scored.sort((a, b) => a[0] - b[0] || a[1].name.length - b[1].name.length || a[1].name.localeCompare(b[1].name)).slice(0, limit).map(([, info]) => info);
}

/** Names that continue what is being typed (at least two letters), for the suggestion list under the editor. */
export function completions(typed: string, list: FunctionInfo[] = catalog, limit = 6): FunctionInfo[] {
  const q = typed.toLowerCase();
  if (q.length < 2) return [];
  return list.filter((i) => i.name.startsWith(q) && i.name !== q).sort((a, b) => a.name.length - b.name.length || a.name.localeCompare(b.name)).slice(0, limit);
}

/** A function name as the editor stores it: upright, whole, with a subscript for the underscore of `speed_at`.
 *  Typing the letters one by one is not safe for every name (`atan2` becomes a·tan 2, `arccsch` arccsc·h), so
 *  the palette and the suggestions insert this instead. */
export const operatorLatex = (name: string) => `\\operatorname{${name.replace(/_(.+)$/, "_{$1}")}}`;

/** The editor actions that write the name, `(`, and empty slots for the other required arguments, caret in the first. */
export function insertionSteps(info: FunctionInfo): ({ latex: string } | { text: string } | "left")[] {
  const steps: ({ latex: string } | { text: string } | "left")[] = [{ latex: operatorLatex(info.name) }, { text: "(" }];
  const slots = Math.max(0, requiredArgs(info.signature) - 1);
  for (let i = 0; i < slots; i++) steps.push({ text: "," });
  for (let i = 0; i < slots; i++) steps.push("left");
  return steps;
}

/** The engine function whose argument list the caret is in, from the LaTeX before the caret, and
 *  the index of the argument: `\operatorname{atan2}\left(1,` is `{ name: "atan2", arg: 1 }`. */
export function callAtCaret(before: string): { name: string; arg: number } | null {
  // Every pair counts, since `[1,2)` closes a square bracket with a round one.
  const open: { at: number; round: boolean }[] = [];
  for (const m of before.matchAll(/\\(left|right)(?![A-Za-z])\s*(.)/g)) {
    if (m[1] === "left") open.push({ at: m.index, round: m[2] === "(" });
    else open.pop();
  }
  const start = open.findLast((pair) => pair.round)?.at;
  if (start === undefined) return null;
  const head = /(?:\\operatorname\{([A-Za-z0-9_{}]+)\}|\\([A-Za-z]+)|([A-Za-z][A-Za-z0-9]*))\s*$/.exec(before.slice(0, start));
  const name = (head?.[1] ?? head?.[2] ?? head?.[3])?.replace(/[{}]/g, "").toLowerCase();
  return name ? { name, arg: argumentIndex(before.slice(start + "\\left(".length)) } : null;
}

/** True inside a `{…}` group of the LaTeX before the caret (a fraction, root, exponent or subscript), but not a `\left\{` set.
 *  There Tab means "next part of the template", so the suggestion list stays out of it. */
export function insideGroup(before: string): boolean {
  let depth = 0;
  for (let i = 0; i < before.length; i++) {
    const c = before[i];
    if (c === "\\") { i += (/^\\(?:[A-Za-z]+|.)/.exec(before.slice(i))?.[0].length ?? 1) - 1; continue; }
    if (c === "{") depth++;
    else if (c === "}") depth--;
  }
  return depth > 0;
}
