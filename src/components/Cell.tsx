import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { latexFromText, renderStatic } from "../mathfield";
import { AUTO_COMMANDS, AUTO_OPERATOR_NAMES, SCRIPT_BREAKS } from "../lib/words";
import { MathInput, type MathInputHandle } from "./Input";
import { isGroupedNumber } from "../lib/table";
import { cn } from "./ui";

/**
 * A table or matrix cell that holds math, as in Desmos: `1/2` is a fraction and `sqrt`
 * a root. A grid can hold thousands of cells and every live math editor is a full
 * editor instance, so a cell shows its math as static markup and turns into an
 * editor only while it has focus. Focusing the cell element (keyboard navigation does
 * `el.focus()`) or clicking it starts editing; leaving it puts the static math back.
 */

/** The typing rules a cell applies when it converts old plain-text cells. */
const TYPING = { autoCommands: AUTO_COMMANDS, autoOperatorNames: AUTO_OPERATOR_NAMES, breakOutOfScripts: SCRIPT_BREAKS, scriptsRequireOperand: true };

const MAX_CACHED = 4000;
const rendered = new Map<string, string>(), converted = new Map<string, string>();
const remember = (cache: Map<string, string>, key: string, value: string) => {
  if (cache.size >= MAX_CACHED) cache.clear();
  cache.set(key, value);
  return value;
};

/** A plain number reads the same as text and as LaTeX. */
const NUMBER = /^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$/;
/** What older saves typed into cells as text: `1/2`, `sqrt(2)`, `2pi`, `a*b`. */
const PLAIN_TEXT = /^[A-Za-z0-9.\s+\-*/^()_,π·−]+$/;

/**
 * The LaTeX a cell shows. Cells saved before cells held math store plain text, which the
 * engine still reads; it is typed through the editor once so it displays as math
 * (`1/2` → `\frac{1}{2}`). Numbers and anything already LaTeX pass through unchanged.
 */
function cellLatex(value: string): string {
  const text = value.trim();
  if (!text || NUMBER.test(text) || text.includes("\\") || !PLAIN_TEXT.test(text) || !/[A-Za-z/*π·]/.test(text)) return value;
  const hit = converted.get(text);
  if (hit !== undefined) return hit;
  const typed = text.replace(/−/g, "-").replace(/·/g, "*").replace(/π/g, "pi");
  // Typed text keeps its brackets inside a root or fraction (`\sqrt{\left(2\right)}`);
  // brackets that fill a whole group say nothing there.
  const latex = latexFromText(typed, TYPING).replace(/\{\\left\(((?:(?!\\left|\\right).)*)\\right\)\}/g, "{$1}");
  return remember(converted, text, latex);
}

function staticMarkup(latex: string): string {
  const hit = rendered.get(latex);
  if (hit !== undefined) return hit;
  return remember(rendered, latex, renderStatic(latex));
}

/** Moves out of a cell. Return true when the move was taken, so the key is consumed. */
export type CellMove = "up" | "down" | "left" | "right" | "next" | "previous" | "enter" | "enter-up";

/** Focus a cell element, with the caret at its start or end once the editor opens. */
export function focusMathCell(el: HTMLElement | null | undefined, at: "start" | "end" = "end") {
  // Focusing a cell that is being edited would take the focus out of its editor.
  if (!el || (el !== document.activeElement && el.contains(document.activeElement))) return;
  el.dataset.caret = at;
  el.focus();
}

type Props = {
  value: string;
  /** `run` is the undo run, as in `MathInput`. */
  onChange: (latex: string, run: number) => void;
  /** Written to `data-cell`, which grids use to find and focus cells. */
  cell: string;
  label: string;
  className?: string;
  onMove: (move: CellMove) => boolean;
  /** Something is wrong with what the cell holds. */
  invalid?: boolean;
  /** Text with tabs or line breaks, from a spreadsheet, or a number the editor would misread (`1,234`); return true when it was taken. */
  onPaste?: (text: string) => boolean;
  /** Backspace in an empty cell. */
  onDeleteEmpty?: () => void;
};

export function MathCell({ value, onChange, cell, label, className, invalid, onMove, onPaste, onDeleteEmpty }: Props) {
  const [editing, setEditing] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const caret = useRef<"start" | "end">("end");
  const latex = cellLatex(value);

  const begin = () => {
    if (editing) return;
    const el = box.current;
    caret.current = el?.dataset.caret === "start" ? "start" : "end";
    if (el) delete el.dataset.caret;
    setEditing(true);
  };
  // The editor focuses itself as soon as it exists.
  const handle = (h: MathInputHandle | null) => { if (h) h.focus(caret.current === "start" ? "start" : true); };
  // Leaving the cell (blur) closes the editor; a cell that lost focus while unmounting stays closed.
  useEffect(() => {
    if (!editing) return;
    const el = box.current;
    const out = (e: FocusEvent) => { if (!el?.contains(e.relatedTarget as Node | null)) setEditing(false); };
    el?.addEventListener("focusout", out);
    return () => el?.removeEventListener("focusout", out);
  }, [editing]);

  // Tab and Enter belong to the grid, not the editor; caught before the editor sees them.
  const keyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    // Enter and Tab may belong to an input method that is still composing.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
    // An open suggestion list takes Tab first.
    if (e.key === "Tab" && !e.shiftKey && box.current?.querySelector("[data-completing]")) return;
    const move: CellMove | null = e.key === "Tab" ? (e.shiftKey ? "previous" : "next")
      : e.key === "Enter" ? (e.shiftKey ? "enter-up" : "enter") : null;
    if (move && onMove(move)) { e.preventDefault(); e.stopPropagation(); }
  };

  return (
    <div ref={box} data-cell={cell} data-value={value} role="gridcell" aria-label={label} aria-invalid={invalid || undefined} tabIndex={editing ? -1 : 0}
      className={cn("math-compact math-cell outline-none", className)}
      onFocus={begin}
      onKeyDownCapture={keyDown}
      onPasteCapture={(e) => {
        const text = e.clipboardData.getData("text/plain");
        if (!onPaste || !(/[\t\r\n]/.test(text) || (!value.trim() && isGroupedNumber(text))) || !onPaste(text)) return;
        e.preventDefault();
        e.stopPropagation();
      }}>
      {editing
        ? <MathInput value={latex} placeholder="" handle={handle} onChange={onChange}
            onMove={(dir) => { onMove(dir); }}
            onExit={(side, deleting) => { if (!deleting) onMove(side); }}
            onCells={onPaste && ((cells) => { onPaste(cells.map((r) => r.join("\t")).join("\n")); })}
            onDeleteEmpty={onDeleteEmpty} />
        : <div className="math-input">
            <div className="math-field mf-field">
              <span className="mf-content" dangerouslySetInnerHTML={{ __html: latex ? staticMarkup(latex) : "" }} />
            </div>
          </div>}
    </div>
  );
}
