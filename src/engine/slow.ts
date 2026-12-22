/** When a calculation has run long enough to say so, and what to suggest. Pure; the notice
 *  (src/components/Slow.tsx) only renders it. */

/** Quiet time before the notice appears. A graph that draws inside this is never interrupted by
 *  chrome; measured passes are in the report of the change that added this file. */
export const SLOW_AFTER_MS = 1500;

export type SlowInput = { busy: boolean; since: number | null; stopped: boolean; loading?: boolean };
export type Slow =
  | { phase: "idle" }
  | { phase: "loading"; hint: string }
  | { phase: "slow"; seconds: number; hint: string }
  | { phase: "stopped"; hint: string };

export function slowHint(mode: "2d" | "3d", seconds: number): string {
  if (mode === "3d") return seconds < 8
    ? "Try a smaller view (zoom in) or hide the surface you are editing."
    : "This is a heavy surface. Zoom in, hide it, or stop and simplify the equation.";
  return seconds < 8
    ? "Try a smaller window (zoom in) or hide the heaviest row."
    : "This is a heavy graph. Zoom in, hide a row, or stop and simplify.";
}

export function slowStatus(s: SlowInput, now: number, mode: "2d" | "3d"): Slow {
  if (s.stopped && !s.busy) return { phase: "stopped", hint: "The graph shows the last finished picture. Edit or move the view to draw again." };
  if (!s.busy || s.since === null) return { phase: "idle" };
  const elapsed = now - s.since;
  if (elapsed < SLOW_AFTER_MS) return { phase: "idle" };
  if (s.loading) return { phase: "loading", hint: "The graph draws once it is here." };
  const seconds = Math.floor(elapsed / 1000);
  return { phase: "slow", seconds, hint: slowHint(mode, seconds) };
}

/** A failure in words. Before the engine has ever started, the download is what failed. */
export function failureText(failure: string, loading: boolean): string {
  return loading ? "The calculation engine could not be loaded. Check your connection." : `The calculation engine stopped: ${failure.replace(/\.+$/, "")}.`;
}

/** Milliseconds until the notice next needs to change: its appearance, then each whole second. */
export function nextTick(s: SlowInput, now: number): number | null {
  if (!s.busy || s.since === null) return null;
  const elapsed = now - s.since;
  return elapsed < SLOW_AFTER_MS ? SLOW_AFTER_MS - elapsed : 1000 - (elapsed % 1000);
}
