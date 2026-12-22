import { useSyncExternalStore } from "react";
import { EMBED } from "../lib/embed";

// Keep in sync with the compact workspace rules in mobile.css.
const query = "(width < 680px), (pointer: coarse) and (height < 500px) and (width < 1000px)";
const layout = window.matchMedia(query);
export const landscapeLayout = window.matchMedia("(width >= 550px) and (height < 500px)");
const touch = window.matchMedia("(any-pointer: coarse)");

const isMobileLayout = () => layout.matches;
/** An embed has no keypad, so its editors keep the system keyboard. */
export const usesTouchKeypad = () => !EMBED && isMobileLayout() && touch.matches;

/** The touch keypad keeps the system keyboard away (`inputMode="none"`), which also shuts out
 *  input methods and non-Latin layouts. This switch lets the keyboard come up beside the keypad. */
const SYSTEM_KEYBOARD = "locus-system-keyboard";
let systemKeyboard = false;
try { systemKeyboard = localStorage.getItem(SYSTEM_KEYBOARD) === "1"; } catch { /* storage may be blocked */ }
const keyboardListeners = new Set<() => void>();
export const setSystemKeyboard = (on: boolean) => {
  systemKeyboard = on;
  try { localStorage.setItem(SYSTEM_KEYBOARD, on ? "1" : "0"); } catch { /* ignore */ }
  keyboardListeners.forEach((fn) => fn());
};
export function useSystemKeyboard() {
  return useSyncExternalStore((fn) => { keyboardListeners.add(fn); return () => { keyboardListeners.delete(fn); }; }, () => systemKeyboard);
}
/** The `inputMode` for an editor's text box: none on the touch keypad unless the system keyboard is on. */
export const touchInputMode = () => (usesTouchKeypad() && !systemKeyboard ? "none" : "");

export function useMobileLayout() {
  return useSyncExternalStore(subscribe, isMobileLayout);
}

function subscribe(onChange: () => void) {
  layout.addEventListener("change", onChange);
  return () => layout.removeEventListener("change", onChange);
}

export function revealExpressionEditor(editor: HTMLElement) {
  const scroll = editor.closest(".expression-scroll");
  if (!scroll) return;
  let field = editor.getBoundingClientRect();
  const panel = scroll.getBoundingClientRect();
  const add = scroll.querySelector<HTMLElement>(".expression-add-area");
  const top = panel.top + (add && getComputedStyle(add).position === "sticky" ? add.offsetHeight : 0);
  // Of a field taller than the panel, the part being typed in.
  if (field.height > panel.bottom - top) field = editor.querySelector(".mf-caret")?.getBoundingClientRect() ?? field;
  if (field.bottom > panel.bottom) scroll.scrollTop += field.bottom - panel.bottom + 6;
  else if (field.top < top) scroll.scrollTop += field.top - top - 6;
}
