import { useEffect, useRef, useState } from "react";
import { keypadTarget } from "./fields";
import { revealExpressionEditor, touchInputMode, usesTouchKeypad } from "./mobile";
import { useGraph } from "../state/store";
import { MathField as Field, type Config } from "../mathfield";
import { AUTO_COMMANDS, AUTO_OPERATOR_NAMES, UNDERSCORED_FUNCTIONS } from "../lib/words";
import { isTableMacro } from "../lib/table";
import { completedTemplate, polarTemplate, type PolarTemplate } from "../lib/polar";
import { callAtCaret, completions, functionCatalog, insertionSteps, insertsWhole, insideGroup, loadCatalog, type FunctionInfo } from "../lib/catalog";
import { Hint, type HintState } from "./Hint";

export type MathAction =
  | { text: string }
  | { latex: string }
  | "fraction"
  | "integral"
  | "indefinite-integral"
  | "left"
  | "right"
  | "next"
  | "backspace"
  | "undo"
  | "redo";
export type MathInputHandle = { focus: (atEnd?: boolean | "start") => void; perform: (action: MathAction, focus?: boolean) => void; reflow?: () => void };
type Props = {
  value: string;
  placeholder?: string;
  onChange: (latex: string) => void;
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

/** Two edits closer together than this merge into a single undo step. */
const COALESCE_MS = 600;
const HISTORY_LIMIT = 150;

const NO_HISTORY = -1e9;

const LETTER = /^[a-z]$/i;
const MODIFIER = /^(Shift|Control|Alt|Meta|CapsLock|AltGraph|Dead|Process|Unidentified)$/;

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
  const [latex, setLatex] = useState(props.value);
  const [focused, setFocused] = useState(false);
  /** What the screen-reader region says: the caret's place after a move, or (null) the document. */
  const [spoken, setSpoken] = useState<string | null>(null);
  /** Function suggestions while a name is typed, then the signature while its arguments are (src/lib/catalog.ts). */
  const [hint, setHint] = useState<HintState | null>(null);
  const hintRef = useRef<HintState | null>(null);
  hintRef.current = hint;
  const dismissed = useRef(false);
  const [, update] = useState(0);
  const refresh = () => update((n) => n + 1);
  const history = useRef<{ past: Snapshot[]; future: Snapshot[]; prev: Snapshot; at: number }>({
    past: [],
    future: [],
    prev: { latex: props.value },
    at: NO_HISTORY,
  });

  const publish = (value: string) => {
    if (value !== emitted.current) {
      emitted.current = value;
      latest.current.onChange(value);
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
    refreshHint();
    setSpoken(null);
    publish(value);
    refresh();
  };

  /** The caret moved without an edit: remember it for undo, and say where it is. */
  const moved = () => {
    const field = fieldRef.current;
    if (!field || suspended.current) return;
    const h = history.current;
    if (field.latex() === h.prev.latex) h.prev = { latex: h.prev.latex, caret: field.caretState() };
    refreshHint();
    setSpoken(field.describeCaret());
  };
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
    dropStaleWord();
    const typed = word.current.length;
    word.current = "";
    fieldRef.current?.eraseLetters(typed);
    for (const step of insertionSteps(info)) perform.current(step, false);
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

  /** Take the typed trigger back out without publishing, so the grid replaces it in one undo step. */
  const replaceWithMatrix = (typed: number, rows?: number, cols?: number) => {
    const field = fieldRef.current;
    if (!field || !latest.current.onMatrix) return;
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
      scriptsRequireOperand: true,
      // The break set makes `+ - = < > * ~ ,` leave a sub/superscript instead of extending it, so `x^2*y` and
      // `y_1~m` continue at top level.
      breakOutOfScripts: "+-=<>~,*",
      sumStartsWithNEquals: true,
      // Desmos: digits typed straight after a letter are its subscript (`x1` → x₁).
      autoSubscriptNumerals: true,
      autoCommands: AUTO_COMMANDS,
      autoOperatorNames: AUTO_OPERATOR_NAMES,
      onTypedText: (text) => typedText(text),
      onKey: (_key, event) => {
        const shown = hintRef.current;
        if (shown?.kind === "complete" && !event.metaKey && !event.ctrlKey && !event.altKey) {
          if (event.key === "Tab") { event.preventDefault(); acceptHint(shown.items[shown.index]); return true; }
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
        if ((event.metaKey || event.ctrlKey) && !event.altKey) {
          const letter = event.key.toLowerCase();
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
      field.destroy();
      fieldRef.current = null;
    };
  }, []);

  useEffect(() => {
    const field = fieldRef.current;
    if (!field || props.value === emitted.current || field.latex() === props.value) return;
    emitted.current = props.value;
    suspended.current = true;
    try {
      field.latex(props.value);
    } finally {
      suspended.current = false;
    }
    history.current.prev = { latex: props.value };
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
    // A keypad edit starts its own undo step.
    const boundary = () => {
      history.current.at = NO_HISTORY;
    };
    if (typeof action === "object" && "text" in action) {
      boundary();
      for (const character of action.text) typedText(character);
    } else if (typeof action === "object") {
      boundary();
      field.write(action.latex);
      editedRef.current();
    } else if (action === "undo") undo();
    else if (action === "redo") redo();
    else if (action === "fraction") {
      boundary();
      typedText("/");
    } else if (action === "integral" || action === "indefinite-integral") {
      boundary();
      field.write(action === "integral" ? "\\int_{0}^{1}" : "\\int");
      editedRef.current();
    } else {
      if (action === "backspace") boundary();
      field.keystroke(
        action === "left" ? "Left" : action === "right" ? "Right" : action === "next" ? "Tab" : "Backspace",
      );
    }
    if (focus) field.focus();
  };

  const speak = () => {
    if (!focused) return "";
    try {
      if (spoken) return spoken;
      return fieldRef.current?.mathspeak() || (latex ? "" : "Empty expression");
    } catch {
      return "";
    }
  };

  return (
    <div
      className={`math-input ${focused ? "is-focused" : ""}`}
      data-math-editor
      data-latex={latex}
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
      <div ref={host} className="math-field" aria-label="Math expression" />
      {!latex && !focused && (
        <span className="math-placeholder">{props.placeholder ?? "Type an expression"}</span>
      )}
      <span className="sr-only" aria-live="polite" aria-atomic="true">{speak()}</span>
      {hint && focused && <Hint hint={hint} anchor={host.current} onPick={acceptHint} />}
    </div>
  );
}
