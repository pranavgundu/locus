import { INKS, type Color } from "../state/model";

export type RGB = [number, number, number];

const cache = new Map<string, RGB>();
const vars = new Map<string, string>();

/** A theme custom property's value, read once per theme: reading computed style on
 * every paint forces a style recalculation each frame. */
export function themeVar(name: `--${string}`): string {
  let value = vars.get(name);
  if (value === undefined) vars.set(name, (value = getComputedStyle(document.documentElement).getPropertyValue(name).trim()));
  return value;
}

function parse(css: string): RGB {
  const hex = css.trim().replace("#", "");
  if (/^[0-9a-f]{6}$/i.test(hex)) return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as RGB;
  if (/^[0-9a-f]{3}$/i.test(hex)) return [0, 1, 2].map((i) => parseInt(hex[i] + hex[i], 16) / 255) as RGB;
  return [0, 0, 0];
}

/** Theme-resolved color for an ink name, raw hex, or CSS variable. */
export function rgb(color: Color | `--${string}`): RGB {
  const hit = cache.get(color);
  if (hit) return hit;
  const name = color.startsWith("--") ? color : (INKS as readonly string[]).includes(color) ? `--ink-${color}` : null;
  const value = name ? getComputedStyle(document.documentElement).getPropertyValue(name) : color;
  const out = parse(value);
  cache.set(color, out);
  return out;
}

export const css = (color: Color) => ((INKS as readonly string[]).includes(color) ? `var(--ink-${color})` : color);

const listeners = new Set<() => void>();
/** Theme switches invalidate resolved colors and redraw every canvas. */
export function onThemeChange(fn: () => void) {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
/** Call after the page's theme changes: drops resolved colors and redraws. */
export function themeChanged() {
  cache.clear();
  vars.clear();
  listeners.forEach((fn) => fn());
}
if (typeof window !== "undefined") {
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", themeChanged);
}
