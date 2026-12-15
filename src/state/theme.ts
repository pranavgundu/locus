import { useSyncExternalStore } from "react";
import { themeChanged } from "../graph/colors";

export type Theme = "system" | "light" | "dark";
const KEY = "locus:theme";
const subscribers = new Set<() => void>();

const read = (): Theme => {
  try {
    const t = localStorage.getItem(KEY);
    return t === "light" || t === "dark" ? t : "system";
  } catch { return "system"; }
};
let current = read();

function apply(theme: Theme) {
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  themeChanged();
}

/** Per-viewer preference; "system" follows the OS setting. */
export function setTheme(theme: Theme) {
  current = theme;
  try { localStorage.setItem(KEY, theme); } catch { /* still applies for this session */ }
  apply(theme);
  subscribers.forEach((fn) => fn());
}

/** Shows a theme for this page only, without touching the visitor's saved preference (embeds). */
export function applyTheme(theme: Theme) {
  current = theme;
  apply(theme);
  subscribers.forEach((fn) => fn());
}

export const useTheme = () => useSyncExternalStore((fn) => { subscribers.add(fn); return () => subscribers.delete(fn); }, () => current);

/** Apply the saved choice before the first paint. */
export const initTheme = () => apply(current);
