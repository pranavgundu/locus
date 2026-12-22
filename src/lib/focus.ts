/** Where the keyboard goes when whatever took it (a dialog, a menu, a popover, presentation mode) closes.
 *  Radix returns focus only to a trigger, and most of the app's dialogs open from a shortcut or a menu. */
import { useGraph } from "../state/store";

/** Whether the last thing used was a pointer: focus handed back after a click should not look like Tab. */
let pointer = false;
if (typeof window !== "undefined") {
  window.addEventListener("pointerdown", () => { pointer = true; }, true);
  window.addEventListener("keydown", (e) => { if (!["Shift", "Control", "Alt", "Meta"].includes(e.key)) pointer = false; }, true);
}

let returning = false;
/** True while focus is being handed back, so a tooltip does not take it for someone arriving. */
export const isReturning = () => returning;

/** Focus without the ring, until focus moves on (or, unless `held`, a key is pressed). */
export function focusQuietly(element: HTMLElement, held = false) {
  element.dataset.quiet = "";
  const clear = () => {
    delete element.dataset.quiet;
    element.removeEventListener("blur", clear);
    element.removeEventListener("keydown", clear);
  };
  if (document.activeElement !== element) element.focus({ preventScroll: true });
  element.addEventListener("blur", clear);
  if (!held) element.addEventListener("keydown", clear);
}

export function returnFocus(element: HTMLElement) {
  returning = true;
  try {
    if (pointer) focusQuietly(element);
    else element.focus({ preventScroll: true });
  } finally { returning = false; }
}

/** True when nothing holds the keyboard. */
export const focusLost = () => !document.activeElement || document.activeElement === document.body;

/** Notes what has the keyboard now; the function it returns gives it back, unless something else has
 *  taken it meanwhile (`force` gives it back regardless). An item of a menu stands for the menu's button. */
export function rememberFocus(): (force?: boolean) => void {
  let element = !focusLost() && document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const menu = element?.closest("[role=menu]");
  if (menu) element = document.getElementById(menu.getAttribute("aria-labelledby") ?? "");
  const row = element?.closest<HTMLElement>("[data-row]")?.dataset.row;
  return (force = false) => {
    if (!force && !focusLost()) return;
    if (element?.isConnected) {
      returnFocus(element);
      if (document.activeElement === element) return;
    }
    // The editor was replaced while the keyboard was away; its row may still be there.
    if (row && useGraph.getState().rows.some((r) => r.id === row)) useGraph.getState().focusRow(row);
  };
}
