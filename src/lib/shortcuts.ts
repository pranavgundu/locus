/** Every app-wide keyboard shortcut, in one table: the keys, what they do, and the help text
 *  the shortcuts dialog shows. Most keys are Desmos's for the same action, so hands that know one
 *  calculator know the other; site/src/content/docs/keys.mdx lists where they differ.
 *
 *  Keys are written `Mod+Shift+K`: `Mod` is ⌘ on a Mac and Ctrl elsewhere; `Ctrl`, `Cmd`, `Alt`
 *  and `Shift` are themselves (⌥ is Alt). Letters match by the character typed, falling back
 *  to the physical key when ⌥ turns it into another character (⌥⇧Z types ¸). */

export const MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

export type ShortcutGroup = "General" | "Expressions" | "Graph" | "Typing math";

export type Shortcut = {
  id: string;
  group: ShortcutGroup;
  label: string;
  /** Keys on a Mac, then elsewhere; several bindings may share one action. */
  mac: string[];
  other: string[];
  /** Also fires while typing in an expression or text field. */
  whileTyping?: boolean;
  /** Further bindings on every platform, honoured but not listed (Ctrl+Z still undoes on a Mac). */
  extra?: string[];
};

const both = (...keys: string[]) => ({ mac: keys, other: keys });

/** The app's shortcuts. Actions live in src/lib/commands.ts, keyed by `id`. Entries in
 *  "Typing math" are handled by the editor itself and listed here only for the help. */
export const SHORTCUTS: Shortcut[] = [
  { id: "help", group: "General", label: "Show keyboard shortcuts", ...both("Mod+/"), whileTyping: true },
  { id: "undo", group: "General", label: "Undo", ...both("Mod+Z"), whileTyping: true, extra: ["Ctrl+Z"] },
  { id: "redo", group: "General", label: "Redo", mac: ["Mod+Shift+Z"], other: ["Ctrl+Y", "Ctrl+Shift+Z"], whileTyping: true, extra: ["Cmd+Y", "Ctrl+Y", "Ctrl+Shift+Z"] },
  { id: "palette", group: "General", label: "Find a function", ...both("Mod+K"), whileTyping: true },
  { id: "save", group: "General", label: "Save graph", ...both("Mod+S"), whileTyping: true },
  { id: "open", group: "General", label: "Open graph", ...both("Mod+O"), whileTyping: true },
  { id: "export", group: "General", label: "Export image", ...both("Mod+Shift+E"), whileTyping: true },
  { id: "clear", group: "General", label: "New graph", ...both("Ctrl+Shift+L"), whileTyping: true },
  { id: "settings", group: "General", label: "Graph settings", mac: ["Ctrl+Cmd+G"], other: ["Ctrl+Alt+G"], whileTyping: true },
  { id: "guide", group: "General", label: "Open the guide", mac: ["Ctrl+Cmd+H"], other: ["Ctrl+Alt+H"], whileTyping: true },
  { id: "keypad", group: "General", label: "Show or hide the keypad", mac: ["Ctrl+K"], other: ["Alt+K"], whileTyping: true },
  { id: "mode", group: "General", label: "Switch between 2D and 3D", mac: ["Ctrl+Cmd+3"], other: ["Ctrl+Alt+3"], whileTyping: true },
  { id: "angle", group: "General", label: "Switch degrees and radians", mac: ["Ctrl+D"], other: ["Alt+D"], whileTyping: true },
  { id: "present", group: "General", label: "Present: show only the graph", mac: ["Ctrl+Cmd+P"], other: ["Ctrl+Alt+P"], whileTyping: true },
  { id: "theme", group: "General", label: "Switch light and dark", mac: ["Ctrl+Cmd+N"], other: ["Ctrl+Alt+N"], whileTyping: true },

  { id: "list", group: "Expressions", label: "Go to the expression list", mac: ["Ctrl+Cmd+E"], other: ["Ctrl+Alt+E"], whileTyping: true },
  { id: "add-expression", group: "Expressions", label: "New expression", mac: ["Ctrl+Cmd+X"], other: ["Ctrl+Alt+X"], whileTyping: true },
  { id: "add-note", group: "Expressions", label: "New note", mac: ["Ctrl+Cmd+O"], other: ["Ctrl+Alt+O"], whileTyping: true },
  { id: "add-folder", group: "Expressions", label: "New folder", mac: ["Ctrl+Cmd+F"], other: ["Ctrl+Alt+F"], whileTyping: true },
  { id: "add-table", group: "Expressions", label: "New table", mac: ["Ctrl+Cmd+T"], other: ["Ctrl+Alt+T"], whileTyping: true },
  { id: "add-image", group: "Expressions", label: "New image", mac: ["Ctrl+Cmd+I"], other: ["Ctrl+Alt+I"], whileTyping: true },
  { id: "duplicate", group: "Expressions", label: "Duplicate the current row", ...both("Ctrl+Shift+C"), whileTyping: true },
  { id: "delete", group: "Expressions", label: "Delete the current row", ...both("Ctrl+Shift+D"), whileTyping: true },
  { id: "hide", group: "Expressions", label: "Show or hide the current row", mac: ["Cmd+Shift+H"], other: ["Alt+Shift+H"], whileTyping: true },
  { id: "style", group: "Expressions", label: "Style the current expression", ...both("Ctrl+Shift+O"), whileTyping: true },
  { id: "move-up", group: "Expressions", label: "Move the current row up", ...both("Alt+ArrowUp"), whileTyping: true },
  { id: "move-down", group: "Expressions", label: "Move the current row down", ...both("Alt+ArrowDown"), whileTyping: true },
  { id: "move-in", group: "Expressions", label: "Move the current row into the folder above or below", mac: ["Ctrl+Cmd+]"], other: ["Alt+]"], whileTyping: true },
  { id: "move-out", group: "Expressions", label: "Move the current row out of its folder", mac: ["Ctrl+Cmd+["], other: ["Alt+["], whileTyping: true },
  { id: "collapse-all", group: "Expressions", label: "Collapse every folder", ...both("Alt+Shift+ArrowUp"), whileTyping: true },
  { id: "expand-all", group: "Expressions", label: "Expand every folder", ...both("Alt+Shift+ArrowDown"), whileTyping: true },
  { id: "select-all", group: "Expressions", label: "Select every row (when not typing)", ...both("Mod+A") },
  { id: "remove-selected", group: "Expressions", label: "Delete the selected rows (when not typing)", ...both("Delete", "Backspace") },
  { id: "deselect", group: "Expressions", label: "Clear the selection", ...both("Escape") },

  { id: "zoom-in", group: "Graph", label: "Zoom in", mac: ["Ctrl+=", "Ctrl+Shift+="], other: ["Alt+=", "Alt+Shift+="], whileTyping: true },
  { id: "zoom-out", group: "Graph", label: "Zoom out", mac: ["Ctrl+-"], other: ["Alt+-"], whileTyping: true },
  { id: "zoom-home", group: "Graph", label: "Default view", mac: ["Ctrl+0"], other: ["Alt+0"], whileTyping: true },
  { id: "zoom-fit", group: "Graph", label: "Zoom to fit the data", ...both("Alt+Shift+Z"), whileTyping: true },
  { id: "focus-graph", group: "Graph", label: "Go to the graph", mac: ["Ctrl+Cmd+J"], other: ["Ctrl+Alt+J"], whileTyping: true },
  { id: "graph-arrows", group: "Graph", label: "Pan (2D) or turn (3D), when the graph has focus", ...both("ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown") },
  { id: "graph-arrows-fast", group: "Graph", label: "Pan or turn in bigger steps", ...both("Shift+ArrowLeft", "Shift+ArrowRight") },
  { id: "graph-zoom-keys", group: "Graph", label: "Zoom, when the graph has focus", ...both("=", "-") },

  { id: "enter", group: "Typing math", label: "New expression below", ...both("Enter") },
  { id: "rows", group: "Typing math", label: "Previous or next expression, note or folder", ...both("ArrowUp", "ArrowDown") },
  { id: "tab", group: "Typing math", label: "Next blank, or out of an exponent", ...both("Tab") },
  { id: "word", group: "Typing math", label: "Move by word", mac: ["Alt+ArrowLeft", "Alt+ArrowRight"], other: ["Ctrl+ArrowLeft", "Ctrl+ArrowRight"] },
  { id: "word-select", group: "Typing math", label: "Select by word", mac: ["Alt+Shift+ArrowLeft"], other: ["Ctrl+Shift+ArrowLeft"] },
  { id: "word-delete", group: "Typing math", label: "Delete a word", mac: ["Alt+Backspace", "Alt+Delete"], other: ["Ctrl+Backspace", "Ctrl+Delete"] },
  { id: "ends", group: "Typing math", label: "Start or end of the expression", mac: ["Cmd+ArrowLeft", "Cmd+ArrowRight"], other: ["Home", "End"] },
  { id: "ends-select", group: "Typing math", label: "Select to the start or end", mac: ["Cmd+Shift+ArrowLeft", "Cmd+Shift+ArrowRight"], other: ["Shift+Home", "Shift+End"] },
  { id: "all", group: "Typing math", label: "Select the whole expression", ...both("Mod+A") },
  { id: "empty", group: "Typing math", label: "Delete an empty row", ...both("Backspace") },
];

/** Shortcuts the app-wide handler acts on; the rest are listed for help only. */
export const HANDLED = new Set([
  "help", "palette", "undo", "redo", "save", "open", "export", "clear", "settings", "guide", "keypad", "mode", "angle", "theme", "present",
  "list", "add-expression", "add-note", "add-folder", "add-table", "add-image", "duplicate", "delete", "hide", "style",
  "move-up", "move-down", "move-in", "move-out", "collapse-all", "expand-all", "select-all", "remove-selected", "deselect",
  "zoom-in", "zoom-out", "zoom-home", "zoom-fit", "focus-graph",
]);

type Chord = { ctrl: boolean; meta: boolean; alt: boolean; shift: boolean; key: string };

function parse(keys: string): Chord {
  const parts = keys.split("+");
  // `Ctrl+Shift+=` splits cleanly; a bare `+` would not, so it is never used as a key name.
  const key = parts.pop()!;
  const has = (m: string) => parts.includes(m);
  const mod = has("Mod");
  return {
    ctrl: has("Ctrl") || (mod && !MAC),
    meta: has("Cmd") || (mod && MAC),
    alt: has("Alt"),
    shift: has("Shift"),
    key: key.length === 1 ? key.toLowerCase() : key,
  };
}

const CODES: Record<string, string> = { Equal: "=", Minus: "-", Slash: "/", BracketLeft: "[", BracketRight: "]", Digit0: "0", NumpadAdd: "=", NumpadSubtract: "-" };

/** The key an event names, as written in the table. */
function eventKey(e: KeyboardEvent): string {
  const k = e.key;
  // ⇧= is `+`: the zoom keys accept either.
  if (k === "+") return "=";
  if (k === "?" && e.code === "Slash") return "/";
  if (k.length === 1 && /[a-z0-9=\-/]/i.test(k)) return k.toLowerCase();
  // On Windows Ctrl+Alt is AltGr, which types characters on many layouts (Czech [ on F, French #
  // on 3, Polish ł on L): there the character typed must be the shortcut's own, or it is typing.
  if (!MAC && e.ctrlKey && e.altKey) return k;
  const code = /^(?:Key([A-Z])|Digit(\d))$/.exec(e.code);
  if (code) return (code[1] ?? code[2]).toLowerCase();
  return CODES[e.code] ?? k;
}

const table = SHORTCUTS.filter((s) => HANDLED.has(s.id))
  .flatMap((s) => [...(MAC ? s.mac : s.other), ...(s.extra ?? [])].map((keys) => ({ shortcut: s, chord: parse(keys) })));

/** The shortcut a key press means, if any. */
export function match(e: KeyboardEvent): Shortcut | undefined {
  const key = eventKey(e);
  return table.find(({ chord: c }) => c.key === key && c.ctrl === e.ctrlKey && c.meta === e.metaKey && c.alt === e.altKey
    // Shifted punctuation carries its own shift, so `=` and `/` ignore it: `+`, `?`, and `/` itself on
    // layouts that shift it (⇧7 on a German keyboard).
    && (c.shift === e.shiftKey || (!c.shift && /^[+?/]$/.test(e.key))))?.shortcut;
}

const MAC_GLYPHS: Record<string, string> = { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Cmd: "⌘", Mod: "⌘" };
const NAMES: Record<string, string> = {
  ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→", Escape: "Esc", Backspace: MAC ? "⌫" : "Backspace",
  Delete: MAC ? "⌦" : "Delete", Enter: MAC ? "↩" : "Enter", "=": "+",
};

/** The keys as this platform writes them, one part per key: `["⌃", "⌘", "X"]`, `["Ctrl", "Alt", "X"]`. */
export function keyParts(keys: string): string[] {
  const parts = keys.split("+");
  const key = parts.pop()!;
  // Mac order is ⌃⌥⇧⌘; elsewhere Ctrl+Alt+Shift.
  const order = MAC ? ["Ctrl", "Alt", "Shift", "Cmd", "Mod"] : ["Mod", "Ctrl", "Alt", "Shift"];
  const mods = order.filter((m) => parts.includes(m)).map((m) => (MAC ? MAC_GLYPHS[m] : m === "Mod" ? "Ctrl" : m));
  return [...mods, NAMES[key] ?? (key.length === 1 ? key.toUpperCase() : key)];
}

/** The first binding of a shortcut, for tooltips: `⌃⌘X` on a Mac, `Ctrl+Alt+X` elsewhere. */
export function keysFor(id: string): string {
  const s = SHORTCUTS.find((x) => x.id === id);
  const keys = s && (MAC ? s.mac : s.other)[0];
  return keys ? keyParts(keys).join(MAC ? "" : "+") : "";
}

/** The first binding in the form `aria-keyshortcuts` takes: `Control+Alt+X`, `Meta+Shift+E`. */
export function ariaKeys(id: string): string | undefined {
  const s = SHORTCUTS.find((x) => x.id === id);
  const keys = s && (MAC ? s.mac : s.other)[0];
  if (!keys) return undefined;
  const names: Record<string, string> = { Mod: MAC ? "Meta" : "Control", Cmd: "Meta", Ctrl: "Control", "/": "Slash", "=": "Plus" };
  return keys.split("+").map((part) => names[part] ?? (part.length === 1 ? part.toUpperCase() : part)).join("+");
}

/** A tooltip with its shortcut: `Zoom in  ⌃+`. */
export const withKeys = (label: string, id: string) => `${label}  ${keysFor(id)}`;

/** Actions that need a mounted component (dialogs, the graph's zoom) register here. */
const commands = new Map<string, () => void>();
export function registerCommand(id: string, run: () => void): () => void {
  commands.set(id, run);
  return () => { if (commands.get(id) === run) commands.delete(id); };
}
export function runCommand(id: string): boolean {
  const run = commands.get(id);
  run?.();
  return !!run;
}
