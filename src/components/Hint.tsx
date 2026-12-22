import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { signatureArgs, type FunctionInfo } from "../lib/catalog";
import { cn } from "./ui";

export type HintState =
  | { kind: "complete"; typed: string; items: FunctionInfo[]; index: number }
  | { kind: "call"; info: FunctionInfo; arg: number };

/** The id of a suggestion, for the editor to point at the chosen one. */
export const optionId = (list: string, index: number) => `${list}-${index}`;

const EDGE = 8;
/** The narrowest strip of graph a hint may be put on. */
const BESIDE = 240;

/** Where a box of this size goes: under the editor, else over it, never on the keypad. With no room for
 *  either (a phone on its side) it goes on the graph beside the list, else where there is more of it. */
function placement(anchor: HTMLElement, box: HTMLElement): CSSProperties {
  const field = anchor.getBoundingClientRect();
  const width = box.offsetWidth, height = box.scrollHeight + 2;
  const left = Math.max(EDGE, Math.min(field.left, window.innerWidth - width - EDGE));
  const keypad = document.querySelector(".graph-keypad")?.getBoundingClientRect();
  const screen = Math.min(window.innerHeight, window.visualViewport?.height ?? Infinity);
  const floor = keypad && keypad.left < left + width && keypad.right > left ? keypad.top : screen;
  const under = floor - field.bottom - 6, over = field.top - EDGE - 2;
  if (height <= under) return { top: field.bottom + 2, left };
  if (height <= over) return { top: field.top - 2 - height, left };
  const list = anchor.closest(".expression-sidebar")?.getBoundingClientRect();
  if (list && list.left >= BESIDE) {
    const room = Math.min(height, screen - 2 * EDGE);
    return { top: Math.max(EDGE, Math.min(field.top, screen - EDGE - room)), right: window.innerWidth - list.left + 4, maxWidth: list.left - EDGE - 4, maxHeight: room };
  }
  return under >= over ? { top: field.bottom + 2, left, maxHeight: under } : { top: EDGE, left, maxHeight: over };
}

/** The suggestions and the signature line beside an expression editor. Rendered to the body at a fixed
 *  position so no scrolling list clips it; mouse presses are kept from taking focus out of the editor. */
export function Hint({ hint, anchor, onPick, id }: { hint: HintState; anchor: HTMLElement | null; onPick: (info: FunctionInfo) => void; id: string }) {
  const box = useRef<HTMLDivElement>(null);
  const [style, setStyle] = useState<CSSProperties>({ top: 0, left: 0, visibility: "hidden" });
  const place = () => {
    if (!anchor || !box.current) return;
    const next = placement(anchor, box.current);
    setStyle((now) => (JSON.stringify(now) === JSON.stringify(next) ? now : next));
  };
  const placeRef = useRef(place);
  placeRef.current = place;
  useLayoutEffect(() => placeRef.current());
  // The list scrolls, the row grows and the keypad opens under it.
  useEffect(() => {
    const move = () => placeRef.current();
    const observer = new ResizeObserver(move);
    if (anchor) observer.observe(anchor);
    window.addEventListener("scroll", move, true);
    window.addEventListener("resize", move);
    return () => { observer.disconnect(); window.removeEventListener("scroll", move, true); window.removeEventListener("resize", move); };
  }, [anchor]);
  const index = hint.kind === "complete" ? hint.index : -1;
  useEffect(() => { box.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" }); }, [index]);
  if (!anchor) return null;
  return createPortal(
    <div ref={box} data-hint={hint.kind} role={hint.kind === "call" ? "status" : undefined} style={style}
      className="fixed z-50 max-w-[min(420px,calc(100vw-16px))] overflow-y-auto rounded-md border border-rule bg-paper px-1 py-1 text-[0.8125rem] shadow-pop"
      onMouseDown={(e) => e.preventDefault()}>
      {hint.kind === "complete"
        ? <div id={id} role="listbox" aria-label="Functions">
          {hint.items.map((info, i) => (
            <div key={info.name} id={optionId(id, i)} role="option" aria-selected={i === hint.index} data-suggestion={info.name} onClick={() => onPick(info)}
              className={cn("flex cursor-pointer items-baseline gap-3 rounded px-2 py-0.5", i === hint.index && "bg-hover")}>
              <span className="font-mono">{info.signature}</span>
              <span className="truncate text-muted">{info.description}</span>
            </div>
          ))}
        </div>
        : <Signature info={hint.info} arg={hint.arg} />}
      {hint.kind === "complete" && <div className="hint-keys px-2 pt-0.5 text-[0.71875rem] italic text-muted">Tab to insert · Esc to dismiss</div>}
    </div>,
    document.body,
  );
}

/** `atan2(y, x)` with the argument being typed in bold. */
function Signature({ info, arg }: { info: FunctionInfo; arg: number }) {
  const args = signatureArgs(info.signature);
  // A trailing `...` repeats the last argument before it.
  const repeat = args.at(-1) === "..." ;
  const at = repeat ? Math.min(arg, args.length - 2) : arg;
  return (
    <div className="px-2 py-0.5">
      <div className="font-mono">
        {info.name}(
        {args.map((a, i) => (
          <span key={i}>{i > 0 && ", "}<span className={cn(i === at && "font-bold text-text underline")}>{a}</span></span>
        ))}
        )
      </div>
      <div className="text-muted">{info.description}</div>
    </div>
  );
}
