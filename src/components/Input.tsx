import { useEffect, useId, useRef, useState } from "react";
import { keypadTarget } from "./fields";
import { revealExpressionEditor, touchInputMode, usesTouchKeypad } from "./mobile";
import { useGraph } from "../state/store";
import { latexFromPaste, MathField as Field, type Config } from "../mathfield";
import { AUTO_COMMANDS, AUTO_OPERATOR_NAMES, SCRIPT_BREAKS, UNDERSCORED_FUNCTIONS } from "../lib/words";
import { isTableMacro } from "../lib/table";
import { completedTemplate, polarTemplate, type PolarTemplate } from "../lib/polar";
import { callAtCaret, completions, functionCatalog, insertionSteps, insertsWhole, insideGroup, loadCatalog, type FunctionInfo } from "../lib/catalog";
import { pastedBlock } from "../lib/block";
import { Hint, optionId, type HintState } from "./Hint";

export type MathAction =
  | { text: string }
  | { latex: string }
  /** Clipboard text, read by the editor's pasting rules. */
  | { paste: string }
  /** A function's name, inserted whole and upright, with its opening bracket. */
  | { call: string }
  | "square"
  | "fraction"
  | "integral"
  | "indefinite-integral"
  | "left"
  | "right"
  | "next"
  | "backspace"
  | "undo"
  | "redo";
export type MathInputHandle = { focus: (atEnd?: boolean | "start") => void; perform: (action: MathAction, focus?: boolean) => void; reflow?: () => void;
  /** Put the caret where the LaTeX before it is `before`, or at the end if there is no such place. */
  focusAfter: (before: string) => void };
type Props = {
  value: string;
  placeholder?: string;
  /** What a screen reader calls the field, whether it has a mistake, and the id of the message about it. */
  label?: string;
  invalid?: boolean;
  describedBy?: string;
  /** `run` changes where an undo step has to start (a paste, a cut, a keypad key), so it belongs in the
   *  store's coalescing key: edits with one `run` may merge, others never do. */
  onChange: (latex: string, run: number) => void;
  onEnter?: () => void;
  /** Called when the row holds just the word `table`; the caller swaps the row for a table. */
  onTable?: () => void;
  /** Called when the word `matrix` is typed, with the expression either side of it; the caller puts a grid there.
   *  Typing `#` and two digits (`#24`, as in Desmos) asks for a grid of that many rows and columns. */
  onMatrix?: (before: string, after: string, rows?: number, cols?: number) => void;
  /** The caret moved (or Backspace deleted) past the left or right edge of the field. */
  onExit?: (side: "left" | "right", deleting: boolean) => void;
  onDeleteEmpty?: () => void;
  onMove?: (direction: "up" | "down") => void;
  /** Several lines were pasted: the field now holds `latex` (the first of them, where the caret was) and
   *  `more` are the rest. Without this the lines are read as one expression. */
  onLines?: (latex: string, more: string[]) => void;
  /** The cells of a spreadsheet were pasted. The field is as it was. */
  onCells?: (cells: string[][]) => void;
  onFocus?: () => void;
  onBlur?: () => void;
  handle?: (handle: MathInputHandle | null) => void;
  /** Chooses the radian or degree form of the polar formula templates. */
  angleMode?: "radians" | "degrees";
};
/** The document and where the caret (and selection) was, as `MathField.caretState` writes it. */
type Snapshot = { latex: string; caret?: string };

type MathField = Field;
type MathConfig = Config;

/** The vocabulary and typing rules of every editor. */
const TYPING: MathConfig = {
  scriptsRequireOperand: true,
  // The break set makes operators, relations and separators leave a sub/superscript instead of extending it, so `x^2*y` and
  // `y_1~m` continue at top level.
  breakOutOfScripts: SCRIPT_BREAKS,
  sumStartsWithNEquals: true,
  // Desmos: digits typed straight after a letter are its subscript (`x1` → x₁).
  autoSubscriptNumerals: true,
  autoCommands: AUTO_COMMANDS,
  autoOperatorNames: AUTO_OPERATOR_NAMES,
};

/** With the decimal comma, `2,5` is a number, so a comma goes on in an exponent or a denominator. */
const typing = (decimalComma?: boolean): MathConfig => decimalComma ? { ...TYPING, breakOutOfScripts: SCRIPT_BREAKS.replace(",", "") } : TYPING;

/** Two edits closer together than this merge into a single undo step. */
const COALESCE_MS = 600;
const HISTORY_LIMIT = 150;

/** How long typing has to pause before a screen reader is given the expression again. */
const SPEAK_MS = 800;

const NO_HISTORY = -1e9;
/** Undo runs are numbered across every editor, so a row's next editor never reuses one. */
let lastRun = 0;

const LETTER = /^[a-z]$/i;
const MODIFIER = /^(Shift|Control|Alt|Meta|CapsLock|AltGraph|Dead|Process|Unidentified)$/;

/** The letters LaTeX was typed from, for checking that a word still ends at the caret. */
const typedLetters = (latex: string) =>
  latex.replace(/\\operatorname\{([A-Za-z]+)\}/g, "$1").replace(/\\([A-Za-z]+) ?/g, "$1").toLowerCase();

/** The editor (`crates/mathfield`, `src/mathfield`) owns rendering, caret,
 *  selection, clipboard, and IME. */
export function MathInput(props: Props) {
  const host = useRef<HTMLDivElement>(null);
  const editorHandle = useRef<MathInputHandle | null>(null);
  const fieldRef = useRef<MathField | null>(null);
  const latest = useRef(props);
  latest.current = props;
  const emitted = useRef(props.value);
  const suspended = useRef(false);
  /** Letters buffered between a function-name `_` and its finished subscript. */
  const pending = useRef<string | null>(null);
  const tails = useRef<string[]>([]);
  /** The run of letters typed since the last other key, for template names. */
  const word = useRef("");
  /** The document and caret as typing last left them: `word` and `dims` hold only while they do. */
  const typedAt = useRef("");
  /** `#` and the digits typed after it, toward a `#24` matrix shortcut. */
  const dims = useRef("");
  const decimalComma = useGraph((s) => s.settings.decimalComma);
  useEffect(() => { fieldRef.current?.configure({ breakOutOfScripts: typing(decimalComma).breakOutOfScripts }); }, [decimalComma]);
  const [latex, setLatex] = useState(props.value);
  const [focused, setFocused] = useState(false);
  /** What the screen-reader region says: the caret's place after a move, or (null) the document. */
  const [spoken, setSpoken] = useState<string | null>(null);
  /** The document in words, once typing it paused. */
  const [told, setTold] = useState<{ latex: string; words: string } | null>(null);
  const suggestions = useId();
  /** Function suggestions while a name is typed, then the signature while its arguments are (src/lib/catalog.ts). */
  const [hint, setHint] = useState<HintState | null>(null);
  const hintRef = useRef<HintState | null>(null);
  hintRef.current = hint;
  const dismissed = useRef(false);
  /** The word Backspace is about to leave, kept if the letters before the caret agree afterwards. */
  const corrected = useRef<string | null>(null);
  const run = useRef(0);
  run.current ||= ++lastRun;
  /** The edit being made is an undo step of its own: what follows may not merge into it. */
  const isolated = useRef(false);
  /** Several edits are one action (accepting a suggestion), so only the first starts a step. */
  const grouped = useRef(false);
  /** Where the caret last was in each recent document, since the app's undo hands back only the LaTeX. */
  const carets = useRef(new Map<string, string>());
  const [, update] = useState(0);
  const refresh = () => update((n) => n + 1);
  const history = useRef<{ past: Snapshot[]; future: Snapshot[]; prev: Snapshot; at: number }>({
    past: [],
    future: [],
    prev: { latex: props.value },
    at: NO_HISTORY,
  });

  /** Start a new undo step, here and in the store. */
  const boundary = () => {
    if (grouped.current) return;
    history.current.at = NO_HISTORY;
    run.current = ++lastRun;
  };
  const rememberCaret = (value: string, caret: string) => {
    const known = carets.current;
    known.delete(value);
    known.set(value, caret);
    if (known.size > HISTORY_LIMIT) known.delete(known.keys().next().value!);
  };

  const publish = (value: string) => {
    if (value !== emitted.current) {
      emitted.current = value;
      latest.current.onChange(value, run.current);
    }
    setLatex(value);
  };

  /** Called after every editor edit; `history.prev` is the state before it. */
  const edited = () => {
    const field = fieldRef.current;
    if (!field || suspended.current) return;
    const h = history.current;
    const value = field.latex();
    if (value !== h.prev.latex) {
      if (performance.now() - h.at > COALESCE_MS) {
        h.past.push(h.prev);
        if (h.past.length > HISTORY_LIMIT) h.past.shift();
        h.future = [];
      }
      h.at = performance.now();
    }
    h.prev = { latex: value, caret: field.caretState() };
    rememberCaret(value, field.caretState());
    if (corrected.current !== null) {
      // Fixing a typo keeps the word going: `matrx`, Backspace, `ix` is still `matrix`.
      const kept = corrected.current;
      corrected.current = null;
      if (kept && typedLetters(field.latexAroundCaret().before).endsWith(kept)) {
        word.current = kept;
        typedAt.current = stamp(field);
      }
    }
    refreshHint();
    setSpoken(null);
    publish(value);
    if (isolated.current) {
      isolated.current = false;
      boundary();
    }
    refresh();
  };

  /** The caret moved without an edit: remember it for undo, and say where it is. */
  const moved = () => {
    const field = fieldRef.current;
    if (!field || suspended.current) return;
    const h = history.current;
    if (field.latex() === h.prev.latex) h.prev = { latex: h.prev.latex, caret: field.caretState() };
    rememberCaret(field.latex(), field.caretState());
    refreshHint();
    setSpoken(field.describeCaret());
  };
  const pasteBlockRef = useRef<(text: string) => boolean>(() => false);
  const editedRef = useRef(edited);
  editedRef.current = edited;
  const movedRef = useRef(moved);
  movedRef.current = moved;

  const stamp = (field: MathField) => `${field.latex()}\0${field.caretState()}`;
  /** Forget the typed run if something else (paste, undo, a click, the keypad) has since changed
   *  the document or the caret, so nothing erases letters that are no longer there. */
  const dropStaleWord = () => {
    const field = fieldRef.current;
    if (field && stamp(field) !== typedAt.current) word.current = dims.current = "";
  };
  /** An open suggestion list may be out of date after an edit; look once the edit is over. */
  const refreshHint = () => {
    if (hintRef.current) setTimeout(() => updateHintRef.current(), 0);
  };

  const updateHint = () => {
    const field = fieldRef.current;
    if (!field) return;
    dropStaleWord();
    const list = functionCatalog();
    // Names holding a typing shortcut (`integral`) cannot be typed letter by letter; the palette inserts them.
    const before = field.latexAroundCaret().before;
    const items = dismissed.current || insideGroup(before) ? [] : completions(word.current, list).filter((i) => !insertsWhole(i.name));
    if (items.length) return setHint({ kind: "complete", typed: word.current, items, index: 0 });
    const call = callAtCaret(before);
    const info = call && list.find((f) => f.name === call.name);
    setHint(info ? { kind: "call", info, arg: call.arg } : null);
  };
  const updateHintRef = useRef(updateHint);
  updateHintRef.current = updateHint;
  /** Finish the name being typed: its letters are replaced by the whole name, `(` and a slot for each further argument. */
  const acceptHint = (info: FunctionInfo) => {
    let typed = 0;
    if (pending.current !== null) {
      // `speed_`: the name replaces the buffered tail too, and the letters are the ones the list was for.
      pending.current = null;
      if (hintRef.current?.kind === "complete") typed = hintRef.current.typed.length;
    } else {
      dropStaleWord();
      typed = word.current.length;
    }
    word.current = "";
    boundary();
    grouped.current = true;
    try {
      fieldRef.current?.eraseLetters(typed);
      for (const step of insertionSteps(info)) perform.current(step, false);
    } finally {
      grouped.current = false;
    }
    fieldRef.current?.focus();
    updateHintRef.current();
  };

  /**
   * Locus function names with underscores (`speed_at`) cannot be typed into
   * the editor directly: the `_` opens a subscript that swallows the argument
   * list that follows. While the typed letters still match one of these names
   * the `_` is suppressed and the letters are buffered here; once the buffer
   * spells (or diverges from) a known tail, the finished subscript is written
   * in one step so the caret ends up *after* it and the rest of the expression
   * types at top level. The backend reads `speed_{at}` back as `speed_at`.
   */
  const flushPending = (reenter: boolean) => {
    const field = fieldRef.current;
    const buffered = pending.current;
    pending.current = null;
    if (!field || buffered === null) return;
    if (!buffered) {
      field.typedText("_");
      return;
    }
    field.write(`_{${buffered}}`);
    if (reenter) field.keystroke("Left");
    editedRef.current();
  };

  const typedText = (text: string) => {
    const field = fieldRef.current;
    if (!field) return;
    if (pending.current !== null) {
      if (LETTER.test(text)) {
        // Case is kept as typed; only the comparison with the known tails ignores it.
        const next = pending.current + text;
        const folded = next.toLowerCase();
        const isPrefix = tails.current.some((tail) => tail.startsWith(folded));
        if (isPrefix && !tails.current.includes(folded)) {
          pending.current = next;
          return;
        }
        // Either a finished name or a subscript of the user's own; the finished-name case ends outside the
        // subscript, the diverged case re-enters it so typing can continue there.
        const finished = tails.current.includes(folded);
        pending.current = finished ? folded : next;
        flushPending(!finished);
        return;
      }
      flushPending(false);
    } else if (text === "_") {
      const head = /([a-zA-Z]+)\}?$/.exec(field.latexAroundCaret().before)?.[1];
      if (head && UNDERSCORED_FUNCTIONS[head]) {
        tails.current = UNDERSCORED_FUNCTIONS[head];
        pending.current = "";
        return;
      }
    }
    dropStaleWord();
    if (field.hasSelection()) boundary();
    // The editor itself never turns letters after a dot into shortcuts: `.null` stays `.null`.
    field.typedText(text);
    word.current = LETTER.test(text) ? word.current + text.toLowerCase() : "";
    const template = completedTemplate(word.current);
    if (template) insertTemplate(template);
    else if (word.current === "table" && latest.current.onTable && isTableMacro(field.latex())) {
      word.current = "";
      latest.current.onTable();
    } else if (word.current === "matrix" && latest.current.onMatrix) {
      word.current = "";
      replaceWithMatrix("matrix".length);
    }
    // `#` then a row count and a column count, one digit each.
    if (word.current.length <= 1) dismissed.current = false;
    dims.current = text === "#" ? "#" : dims.current && /^[1-9]$/.test(text) ? dims.current + text : "";
    if (dims.current.length === 3 && latest.current.onMatrix) {
      const [rows, cols] = [Number(dims.current[1]), Number(dims.current[2])];
      dims.current = "";
      replaceWithMatrix(3, rows, cols);
    }
    if (fieldRef.current) typedAt.current = stamp(fieldRef.current);
    updateHintRef.current();
  };

  /** Paste clipboard text that is several expressions or a block of cells; false when it is one
   *  expression, which the editor pastes. The caller changes the list in a single undo step. */
  const pasteBlock = (text: string): boolean => {
    const field = fieldRef.current;
    const { onLines, onCells } = latest.current;
    const block = field && (onLines || onCells) ? pastedBlock(text) : null;
    if (!field || !block || !("cells" in block ? onCells : onLines)) return false;
    isolated.current = false;
    if ("cells" in block) onCells!(block.cells);
    else {
      suspended.current = true;
      try {
        field.paste(block.lines[0]);
      } finally {
        suspended.current = false;
      }
      const value = field.latex();
      history.current.prev = { latex: value, caret: field.caretState() };
      emitted.current = value;
      setLatex(value);
      setHint(null);
      onLines!(value, block.lines.slice(1).map((line) => latexFromPaste(line, typing(useGraph.getState().settings.decimalComma))));
    }
    boundary();
    return true;
  };

  /** Take the typed trigger back out without publishing, so the grid replaces it in one undo step. */
  const replaceWithMatrix = (typed: number, rows?: number, cols?: number) => {
    const field = fieldRef.current;
    if (!field || !latest.current.onMatrix) return;
    // The grid splits the row in two, and a fraction, root or script cannot be split: keep the word.
    if (insideGroup(field.latexAroundCaret().before)) return;
    suspended.current = true;
    let around;
    try {
      field.eraseLetters(typed);
      around = field.latexAroundCaret();
    } finally {
      suspended.current = false;
    }
    latest.current.onMatrix(around.before, around.after, rows, cols);
  };

  /**
   * Replace a just-typed template name (`polararea`) with its formula and put
   * the caret in the first blank: an integral's lower bound, otherwise the
   * leftmost blank the formula added.
   */
  const insertTemplate = (name: PolarTemplate) => {
    const field = fieldRef.current;
    word.current = "";
    if (!field) return;
    field.eraseLetters(name.length);
    field.writeIntoBlank(polarTemplate(name, latest.current.angleMode ?? "radians"));
    editedRef.current();
  };

  const apply = (snap: Snapshot) => {
    const field = fieldRef.current;
    if (!field) return;
    suspended.current = true;
    try {
      field.latex(snap.latex);
    } finally {
      suspended.current = false;
    }
    if (snap.caret) field.restoreCaret(snap.caret);
    history.current.prev = { latex: snap.latex, caret: field.caretState() };
    history.current.at = NO_HISTORY;
    publish(snap.latex);
    field.focus();
    refresh();
  };
  const undo = () => {
    const h = history.current;
    const target = h.past.pop();
    if (!target) return;
    if (h.prev.latex !== target.latex) h.future.push(h.prev);
    apply(target);
  };
  const redo = () => {
    const h = history.current;
    const target = h.future.pop();
    if (!target) return;
    if (h.prev.latex !== target.latex) h.past.push(h.prev);
    apply(target);
  };

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const config: MathConfig = {
      ...typing(useGraph.getState().settings.decimalComma),
      onTypedText: (text) => typedText(text),
      onPaste: (text) => pasteBlockRef.current(text),
      onKey: (_key, event) => {
        const shown = hintRef.current;
        if (shown?.kind === "complete" && !event.metaKey && !event.ctrlKey && !event.altKey) {
          if (event.key === "Tab" && !event.shiftKey) { event.preventDefault(); acceptHint(shown.items[shown.index]); return true; }
          if (event.key === "Escape") { event.preventDefault(); dismissed.current = true; setHint(null); return true; }
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            const step = event.key === "ArrowDown" ? 1 : -1;
            setHint({ ...shown, index: (shown.index + step + shown.items.length) % shown.items.length });
            return true;
          }
        }
        // Caret moves change which call (and argument) the caret is in; look once the editor has acted.
        if (event.key.length > 1 && !MODIFIER.test(event.key)) setTimeout(() => updateHintRef.current(), 0);
        corrected.current = null;
        isolated.current = false;
        const deletes = event.key === "Backspace" || event.key === "Delete";
        if (deletes && fieldRef.current?.hasSelection()) {
          // Deleting a selection undoes on its own, so what was typed just before it comes back.
          boundary();
          isolated.current = true;
        } else if (event.key === "Backspace" && pending.current === null && !event.metaKey && !event.ctrlKey && !event.altKey) {
          dropStaleWord();
          corrected.current = word.current.slice(0, -1);
        }
        if ((event.metaKey || event.ctrlKey) && !event.altKey) {
          const letter = event.key.toLowerCase();
          // Selecting everything moves the caret without an edit.
          if (letter === "a") setTimeout(() => movedRef.current(), 0);
          if (letter === "z" || letter === "y") {
            event.preventDefault();
            if (pending.current !== null) flushPending(false);
            if (letter === "y" || event.shiftKey) redo();
            else undo();
            return true;
          }
        }
        if (event.key === "Backspace" && pending.current !== null) {
          event.preventDefault();
          pending.current = pending.current === "" ? null : pending.current.slice(0, -1);
          return true;
        }
        // Letters reach `overrideTypedText` right after their keydown, so only
        // non-letter keys (navigation, deletion, punctuation) flush the buffer.
        // So do shortcuts (select all, paste), which act on the document before the next letter.
        if ((!LETTER.test(event.key) || event.metaKey || event.ctrlKey) && !MODIFIER.test(event.key)) {
          if (pending.current !== null) flushPending(false);
          word.current = "";
        }
        // Moving or deleting abandons a half-typed `#24`.
        if (event.key.length > 1 && !MODIFIER.test(event.key)) dims.current = "";
        return false;
      },
      handlers: {
        edit: () => editedRef.current(),
        moved: () => movedRef.current(),
        enter: () => latest.current.onEnter?.(),
        upOutOf: () => latest.current.onMove?.("up"),
        downOutOf: () => latest.current.onMove?.("down"),
        moveOutOf: (dir) => latest.current.onExit?.(dir, false),
        deleteOutOf: (dir) => {
          if (dir === "left" && fieldRef.current?.latex() === "") latest.current.onDeleteEmpty?.();
          else latest.current.onExit?.(dir, true);
        },
      },
    };
    const field = new Field(element, config);
    fieldRef.current = field;
    const keyboard = field.keyboard;
    const prepareTouchInput = () => {
      keyboard.inputMode = touchInputMode();
    };
    prepareTouchInput();
    // Before the field takes focus (its own listener is on pointerdown), so the right keyboard shows.
    element.addEventListener("pointerdown", prepareTouchInput, true);
    // A buffered subscript belongs where it was typed: write it before a click moves the caret
    // or the clipboard changes the document.
    const settle = () => {
      if (pending.current !== null) flushPending(false);
    };
    const settling = ["pointerdown", "paste", "cut"] as const;
    for (const type of settling) element.addEventListener(type, settle, true);
    // A paste or a cut undoes on its own, however soon it follows the typing.
    const isolate = () => {
      boundary();
      isolated.current = true;
    };
    for (const type of ["paste", "cut"] as const) element.addEventListener(type, isolate, true);
    suspended.current = true;
    try {
      field.latex(latest.current.value);
    } finally {
      suspended.current = false;
    }
    history.current.prev = { latex: field.latex() };
    history.current.at = NO_HISTORY;
    emitted.current = field.latex();
    setLatex(field.latex());
    return () => {
      element.removeEventListener("pointerdown", prepareTouchInput, true);
      for (const type of settling) element.removeEventListener(type, settle, true);
      for (const type of ["paste", "cut"] as const) element.removeEventListener(type, isolate, true);
      field.destroy();
      fieldRef.current = null;
    };
  }, []);

  useEffect(() => {
    const field = fieldRef.current;
    if (!field || props.value === emitted.current || field.latex() === props.value) return;
    emitted.current = props.value;
    // The document is a different one now (undo, another editor): nothing half-typed belongs in it.
    pending.current = null;
    word.current = dims.current = "";
    setHint(null);
    const was = field.caretState();
    suspended.current = true;
    try {
      field.latex(props.value);
    } finally {
      suspended.current = false;
    }
    // Undo puts the caret back where it was in that document; any other change leaves it where it is.
    const caret = carets.current.get(props.value) ?? (field.host.contains(document.activeElement) ? was : undefined);
    if (caret) field.restoreCaret(caret);
    history.current.prev = { latex: props.value, caret: field.caretState() };
    history.current.at = NO_HISTORY;
    setLatex(props.value);
  }, [props.value]);

  useEffect(() => {
    const handle: MathInputHandle = {
      focus: (atEnd = true) => {
        const field = fieldRef.current;
        if (!field) return;
        if (pending.current !== null) flushPending(false);
        field.keyboard.inputMode = touchInputMode();
        if (atEnd === "start") field.moveToLeftEnd();
        else if (atEnd) field.moveToRightEnd();
        field.focus();
        refresh();
      },
      focusAfter: (before) => {
        const field = fieldRef.current;
        if (!field) return;
        field.moveToRightEnd();
        const end = field.caretState();
        suspended.current = true;
        try {
          for (let steps = 0; field.latexAroundCaret().before !== before; steps++) {
            const at = field.caretState();
            field.keystroke("Left");
            if (field.caretState() === at || steps > 2000) {
              field.restoreCaret(end);
              break;
            }
          }
        } finally {
          suspended.current = false;
        }
        field.focus();
        refresh();
      },
      perform: (action, focus) => {
        if (editorHandle.current === handle) perform.current(action, focus);
      },
    };
    editorHandle.current = handle;
    latest.current.handle?.(handle);
    return () => {
      if (keypadTarget.current === handle) keypadTarget.current = null;
      editorHandle.current = null;
      latest.current.handle?.(null);
    };
  }, []);

  const perform = useRef<MathInputHandle["perform"]>(() => {});
  perform.current = (action, focus = true) => {
    const field = fieldRef.current;
    if (!field) return;
    if (pending.current !== null) flushPending(false);
    // Keypad keys pressed quickly undo together in the app, as typing does; one that replaces a
    // selection is a step of its own, so what it replaced comes back.
    const keyed = () => {
      if (field.hasSelection()) boundary();
      else if (!grouped.current) history.current.at = NO_HISTORY;
    };
    if (typeof action === "object" && "text" in action) {
      keyed();
      for (const character of action.text) typedText(character);
    } else if (typeof action === "object" && "paste" in action) {
      boundary();
      isolated.current = true;
      // Into a new row, the caret belongs to that row now.
      if (pasteBlock(action.paste)) return;
      field.paste(action.paste);
    } else if (typeof action === "object" && "call" in action) {
      keyed();
      field.write(`\\operatorname{${action.call}}`);
      typedText("(");
    } else if (typeof action === "object") {
      keyed();
      field.write(action.latex);
      editedRef.current();
    } else if (action === "square") {
      keyed();
      field.square();
    } else if (action === "undo") undo();
    else if (action === "redo") redo();
    else if (action === "fraction") {
      keyed();
      typedText("/");
    } else if (action === "integral" || action === "indefinite-integral") {
      keyed();
      field.write(action === "integral" ? "\\int_{0}^{1}" : "\\int");
      editedRef.current();
    } else {
      if (action === "backspace") keyed();
      field.keystroke(
        action === "left" ? "Left" : action === "right" ? "Right" : action === "next" ? "Tab" : "Backspace",
      );
    }
    if (focus) field.focus();
  };

  useEffect(() => {
    const input = host.current?.querySelector("textarea");
    if (!input) return;
    const set = (name: string, value: string | undefined) => { if (value) input.setAttribute(name, value); else input.removeAttribute(name); };
    set("aria-label", props.label ?? "Math expression");
    set("aria-invalid", props.invalid ? "true" : undefined);
    set("aria-describedby", props.describedBy);
  }, [props.label, props.invalid, props.describedBy]);

  pasteBlockRef.current = pasteBlock;

  // Read out at every key, an expression queues up whole behind each letter; it waits for a pause instead.
  useEffect(() => {
    if (!focused || spoken !== null) return;
    const timer = setTimeout(() => {
      try {
        setTold({ latex, words: fieldRef.current?.mathspeak() || (latex ? "" : "Empty expression") });
      } catch { /* the field went away */ }
    }, SPEAK_MS);
    return () => clearTimeout(timer);
  }, [focused, spoken, latex]);
  const speech = !focused ? "" : spoken ?? (told?.latex === latex ? told.words : "");

  // The text box points a screen reader at the suggestions and the chosen one.
  const chosen = focused && hint?.kind === "complete" ? hint.index : -1;
  useEffect(() => {
    const keyboard = fieldRef.current?.keyboard;
    if (!keyboard) return;
    keyboard.setAttribute("aria-autocomplete", "list");
    keyboard.setAttribute("aria-haspopup", "listbox");
    if (chosen < 0) {
      keyboard.removeAttribute("aria-controls");
      keyboard.removeAttribute("aria-activedescendant");
    } else {
      keyboard.setAttribute("aria-controls", suggestions);
      keyboard.setAttribute("aria-activedescendant", optionId(suggestions, chosen));
    }
  }, [chosen, suggestions]);

  // The row being typed in stays in view as it grows and as the panel around it changes size.
  useEffect(() => {
    const editor = host.current?.parentElement;
    const panel = editor?.closest(".expression-scroll");
    if (!focused || !editor || !panel) return;
    let settled = false;
    const observer = new ResizeObserver(() => {
      // The first report is of the sizes as they are.
      if (settled) revealExpressionEditor(editor);
      settled = true;
    });
    observer.observe(editor);
    observer.observe(panel);
    return () => observer.disconnect();
  }, [focused]);

  return (
    <div
      className={`math-input ${focused ? "is-focused" : ""}`}
      data-math-editor
      data-latex={latex}
      data-completing={hint?.kind === "complete" && focused ? "" : undefined}
      onMouseDown={() => { word.current = ""; }}
      onFocus={() => {
        if (focused) return;
        setFocused(true);
        keypadTarget.current = editorHandle.current;
        if (usesTouchKeypad()) {
          useGraph.setState({ keypad: true });
          requestAnimationFrame(() => {
            const editor = host.current?.parentElement;
            if (editor?.contains(document.activeElement)) revealExpressionEditor(editor);
          });
        }
        latest.current.onFocus?.();
        void loadCatalog().catch(() => {});
      }}
      onBlur={() => {
        if (keypadTarget.current === editorHandle.current) keypadTarget.current = null;
        if (pending.current !== null) flushPending(false);
        setHint(null);
        if (!focused) return;
        setFocused(false);
        latest.current.onBlur?.();
        refresh();
      }}
    >
      <div ref={host} className="math-field" />
      {!latex && !focused && (
        <span className="math-placeholder">{props.placeholder ?? "Type an expression"}</span>
      )}
      <span className="sr-only" aria-live="polite" aria-atomic="true">{speech}</span>
      {hint && focused && <Hint hint={hint} anchor={host.current} onPick={acceptHint} id={suggestions} />}
    </div>
  );
}
