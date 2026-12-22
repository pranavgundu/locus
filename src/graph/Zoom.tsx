import { type ReactNode } from "react";
import { withKeys } from "../lib/shortcuts";

export function ZoomControls({ onIn, onOut, onHome, onFit, locked, homeLocked = locked, atNear, atFar, children }: { /** The view is as close, or as far out, as it goes. */ atNear?: boolean; atFar?: boolean; onIn: () => void; onOut: () => void; onHome: () => void; onFit?: () => void; locked?: boolean; homeLocked?: boolean; children?: ReactNode }) {
  const btn = "grid h-8 w-8 place-items-center rounded-md text-muted hover:bg-hover hover:text-text disabled:opacity-35 disabled:hover:bg-transparent";
  const svg = { viewBox: "0 0 24 24", className: "h-[18px] w-[18px] fill-none stroke-current", strokeWidth: 1.5, strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
  return (
    <div className="plot-controls absolute right-3.5 top-3.5 flex flex-col rounded-[9px] border border-rule bg-paper/90 p-[3px] shadow-[0_1px_4px_rgb(0_0_0/0.06)]">
      <button className={btn} title={atNear ? "This is as close as the graph goes" : withKeys("Zoom in", "zoom-in")} aria-label="Zoom in" disabled={locked || atNear} onClick={onIn}><svg {...svg}><path d="M12 5v14M5 12h14" /></svg></button>
      <button className={btn} title={atFar ? "This is as far out as the graph goes" : withKeys("Zoom out", "zoom-out")} aria-label="Zoom out" disabled={locked || atFar} onClick={onOut}><svg {...svg}><path d="M5 12h14" /></svg></button>
      <button className={btn} title={withKeys("Reset view", "zoom-home")} aria-label="Reset view" disabled={homeLocked} onClick={onHome}><svg {...svg}><path d="M4 11 12 4l8 7" /><path d="M6 10v9h12v-9" /></svg></button>
      {onFit && <button className={btn} title={withKeys("Zoom fit", "zoom-fit")} aria-label="Zoom fit" disabled={locked} onClick={onFit}><svg {...svg}><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" /><circle cx="12" cy="12" r="2.2" /></svg></button>}
      {children}
    </div>
  );
}
