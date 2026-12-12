import { useSyncExternalStore } from "react";

// Keep in sync with the compact workspace rules in mobile.css.
const query = "(width < 680px), (pointer: coarse) and (height < 500px) and (width < 1000px)";
const layout = window.matchMedia(query);
export const landscapeLayout = window.matchMedia("(width >= 550px) and (height < 500px)");
const touch = window.matchMedia("(any-pointer: coarse)");

const isMobileLayout = () => layout.matches;
export const usesTouchKeypad = () => isMobileLayout() && touch.matches;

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
  const field = editor.getBoundingClientRect();
  const panel = scroll.getBoundingClientRect();
  const add = scroll.querySelector<HTMLElement>(".expression-add-area");
  const top = panel.top + (add && getComputedStyle(add).position === "sticky" ? add.offsetHeight : 0);
  if (field.bottom > panel.bottom) scroll.scrollTop += field.bottom - panel.bottom + 6;
  else if (field.top < top) scroll.scrollTop += field.top - top - 6;
}
