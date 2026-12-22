import { useRef, type PointerEvent } from "react";
import { useGraph } from "../../state/store";
import { landscapeLayout } from "../mobile";
import { Icon, IconButton } from "../ui";

export type TraySize = "collapsed" | "split" | "expanded";
const sizes: TraySize[] = ["collapsed", "split", "expanded"];

export function ExpressionTray({ size, onSizeChange }: { size: TraySize; onSizeChange: (size: TraySize) => void }) {
  const keypad = useGraph((s) => s.keypad);
  const canUndo = useGraph((s) => s.past.length > 0);
  const canRedo = useGraph((s) => s.future.length > 0);
  const drag = useRef<{ id: number; start: number; horizontal: boolean } | null>(null);
  const swiped = useRef(false);

  const start = (event: PointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0 || drag.current) return;
    const horizontal = size !== "collapsed" && landscapeLayout.matches;
    drag.current = { id: event.pointerId, start: horizontal ? event.clientX : event.clientY, horizontal };
    swiped.current = false;
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const end = (event: PointerEvent<HTMLButtonElement>) => {
    const start = drag.current;
    if (!start || start.id !== event.pointerId) return;
    drag.current = null;
    const distance = start.start - (start.horizontal ? event.clientX : event.clientY);
    if (event.type !== "pointerup" || Math.abs(distance) < 28) return;
    swiped.current = true;
    const index = sizes.indexOf(size) + Math.sign(distance);
    onSizeChange(sizes[Math.max(0, Math.min(sizes.length - 1, index))]);
  };

  return (
    <div className="expression-tray">
      <button className="tray-handle" type="button" aria-expanded={size !== "collapsed"} aria-controls="expression-panel"
        onPointerDown={start} onPointerUp={end} onPointerCancel={end} onLostPointerCapture={end}
        onClick={(event) => {
          if (event.detail && swiped.current) return;
          onSizeChange(size === "collapsed" ? "split" : "collapsed");
        }}>
        <Icon name="chevron" className={size === "collapsed" ? "rotate-180" : undefined} />
        <span className="truncate">Expressions</span>
      </button>
      <div className="flex items-center">
        <IconButton label={size === "expanded" ? "Reduce expression tray" : "Expand expression tray"}
          onClick={() => onSizeChange(size === "expanded" ? "split" : "expanded")}>
          <Icon name={size === "expanded" ? "shrink" : "expand"} />
        </IconButton>
        <IconButton label="Undo" disabled={!canUndo} onClick={() => useGraph.getState().undo()}><Icon name="undo" /></IconButton>
        <IconButton label="Redo" disabled={!canRedo} onClick={() => useGraph.getState().redo()}><Icon name="redo" /></IconButton>
        <IconButton label={keypad ? "Hide keypad" : "Show keypad"} aria-pressed={keypad} active={keypad} onClick={() => {
          if (size === "collapsed") onSizeChange("split");
          if (keypad && document.activeElement instanceof HTMLElement && document.activeElement.closest("[data-math-editor]")) {
            document.activeElement.blur();
          }
          useGraph.getState().toggleKeypad();
        }}><Icon name="keypad" className="h-5 w-5" /></IconButton>
      </div>
    </div>
  );
}
