import { createPortal } from "react-dom";
import { signatureArgs, type FunctionInfo } from "../lib/catalog";
import { cn } from "./ui";

export type HintState =
  | { kind: "complete"; typed: string; items: FunctionInfo[]; index: number }
  | { kind: "call"; info: FunctionInfo; arg: number };

/** The suggestions and the signature line under an expression editor. Rendered to the body at a fixed
 *  position so no scrolling list clips it; mouse presses are kept from taking focus out of the editor. */
export function Hint({ hint, anchor, onPick }: { hint: HintState; anchor: HTMLElement | null; onPick: (info: FunctionInfo) => void }) {
  const rect = anchor?.getBoundingClientRect();
  if (!rect) return null;
  const style = { top: rect.bottom + 2, left: Math.max(8, Math.min(rect.left, window.innerWidth - 300)) };
  return createPortal(
    <div data-hint={hint.kind} role={hint.kind === "complete" ? "listbox" : "status"} style={style}
      className="fixed z-50 max-w-[min(420px,calc(100vw-16px))] rounded-md border border-rule bg-paper px-1 py-1 text-[13px] shadow-pop"
      onMouseDown={(e) => e.preventDefault()}>
      {hint.kind === "complete"
        ? hint.items.map((info, i) => (
          <div key={info.name} role="option" aria-selected={i === hint.index} data-suggestion={info.name} onClick={() => onPick(info)}
            className={cn("flex cursor-pointer items-baseline gap-3 rounded px-2 py-0.5", i === hint.index && "bg-hover")}>
            <span className="font-mono">{info.signature}</span>
            <span className="truncate text-muted">{info.description}</span>
          </div>
        ))
        : <Signature info={hint.info} arg={hint.arg} />}
      {hint.kind === "complete" && <div className="px-2 pt-0.5 text-[11.5px] italic text-muted">Tab to insert · Esc to dismiss</div>}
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
