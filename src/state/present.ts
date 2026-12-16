import { useSyncExternalStore } from "react";

/** Presentation mode: the graph alone, without the toolbar, the expression list or the keypad. Not
 *  saved with the graph and not remembered between visits; a link can ask for it (`?present=1`). */
let presenting = false;
const subscribers = new Set<() => void>();

export function setPresenting(on: boolean) {
  if (presenting === on) return;
  presenting = on;
  subscribers.forEach((fn) => fn());
}
export const togglePresenting = () => setPresenting(!presenting);
export const isPresenting = () => presenting;
export const usePresenting = () => useSyncExternalStore((fn) => { subscribers.add(fn); return () => subscribers.delete(fn); }, () => presenting);
