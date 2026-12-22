/**
 * shadcn/ui-style primitives on Radix, restyled for the paper theme:
 * hairline rules, warm shadows, Latin Modern throughout, no SaaS chrome.
 */
import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import { forwardRef, useRef, useState, type ComponentPropsWithoutRef, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { Dialog as D, DropdownMenu as M, Popover as P, Slider as S, Tooltip as T } from "radix-ui";
import { focusLost, isReturning, rememberFocus, returnFocus } from "../../lib/focus";

export const cn = (...v: ClassValue[]) => twMerge(clsx(v));

const surface = "z-50 rounded-lg border border-rule bg-paper text-text shadow-pop outline-none data-[state=open]:animate-[pop-in_120ms_ease-out]";

/** Notes the focused element as the surface it sits in opens. It renders before anything inside takes focus. */
function Remember({ into }: { into: { current: ((force?: boolean) => void) | null } }) {
  useState(() => { into.current = rememberFocus(); });
  return null;
}

export const Popover = P.Root;
export const PopoverTrigger = P.Trigger;
export const PopoverAnchor = P.Anchor;
export const PopoverContent = forwardRef<HTMLDivElement, ComponentPropsWithoutRef<typeof P.Content>>(
  ({ className, sideOffset = 6, children, onCloseAutoFocus, ...props }, ref) => {
    const back = useRef<((force?: boolean) => void) | null>(null);
    const outside = useRef(false);
    return (
      <P.Portal>
        {/* Closing returns to what had the keyboard, which is not the trigger when a shortcut opened this.
            A click elsewhere has already chosen where to go. */}
        <P.Content ref={ref} sideOffset={sideOffset} collisionPadding={12}
          onOpenAutoFocus={() => { outside.current = false; }} onInteractOutside={() => { outside.current = true; }}
          onCloseAutoFocus={(e) => { onCloseAutoFocus?.(e); if (e.defaultPrevented) return; e.preventDefault(); if (!outside.current) back.current?.(); }}
          className={cn(surface, "locus-popover max-h-[var(--radix-popover-content-available-height)] overflow-y-auto p-4 text-[0.9375rem]", className)} {...props}>
          <Remember into={back} />
          {children}
        </P.Content>
      </P.Portal>
    );
  },
);

export const TooltipProvider = T.Provider;
export function Tip({ label, children, side = "bottom" }: { label: string; children: ReactNode; side?: "top" | "bottom" | "left" | "right" }) {
  return (
    <T.Root delayDuration={350}>
      {/* Focus coming back from a menu or a dialog is not a request for the name. */}
      <T.Trigger asChild onFocus={(e) => { if (isReturning()) e.preventDefault(); }}>{children}</T.Trigger>
      <T.Portal>
        <T.Content side={side} sideOffset={6} className="z-50 rounded bg-text px-2 py-0.5 text-[0.78125rem] text-paper">{label}</T.Content>
      </T.Portal>
    </T.Root>
  );
}

export const Menu = M.Root;
export const MenuTrigger = M.Trigger;
export const MenuContent = forwardRef<HTMLDivElement, ComponentPropsWithoutRef<typeof M.Content>>(
  ({ className, sideOffset = 6, onCloseAutoFocus, ...props }, ref) => (
    <M.Portal>
      <M.Content ref={ref} sideOffset={sideOffset} collisionPadding={12}
        onCloseAutoFocus={(e) => {
          onCloseAutoFocus?.(e);
          if (e.defaultPrevented) return;
          e.preventDefault();
          const trigger = document.getElementById((e.currentTarget as HTMLElement).getAttribute("aria-labelledby") ?? "");
          if (trigger && focusLost()) returnFocus(trigger);
        }}
        className={cn(surface, "locus-menu max-h-[var(--radix-dropdown-menu-content-available-height)] min-w-[200px] overflow-y-auto p-1.5 text-[0.9375rem]", className)} {...props} />
    </M.Portal>
  ),
);
export const MenuItem = forwardRef<HTMLDivElement, ComponentPropsWithoutRef<typeof M.Item> & { hint?: string }>(
  ({ className, hint, children, ...props }, ref) => (
    <M.Item ref={ref} className={cn("flex cursor-default items-center justify-between gap-6 rounded px-2.5 py-1.5 outline-none data-[highlighted]:bg-hover", className)} {...props}>
      <span>{children}</span>
      {/* Shown, not read: the item's name stays its label, and keys belong in aria-keyshortcuts. */}
      {hint && <span aria-hidden className="text-[0.8125rem] text-muted">{hint}</span>}
    </M.Item>
  ),
);
export const MenuSeparator = () => <M.Separator className="my-1 h-px bg-rule-2" />;

export const Dialog = D.Root;
/** `--dialog-top` in `className` moves a dialog; it is never taller than the window. `close` adds a corner button, for a dialog
 *  with no Cancel or Close of its own, and `command` names the shortcut that toggles it (App.tsx lets that key through). */
export function DialogContent({ title, description, children, className, close, command }: { title: string; description?: string; children: ReactNode; className?: string; close?: boolean; command?: string }) {
  const back = useRef<((force?: boolean) => void) | null>(null);
  return (
    <D.Portal>
      <D.Overlay className="fixed inset-0 z-40 bg-scrim" />
      <D.Content data-command={command} onCloseAutoFocus={(e) => { e.preventDefault(); back.current?.(); }}
        className={cn(surface, "locus-dialog fixed left-1/2 top-[var(--dialog-top)] max-h-[calc(100dvh-var(--dialog-top)-12px)] w-[min(560px,calc(100vw-32px))] -translate-x-1/2 overflow-y-auto p-5 [--dialog-top:18dvh]", className)}>
        <Remember into={back} />
        <D.Title className="pr-8 text-[1.1875rem]">{title}</D.Title>
        {description && <D.Description className="mt-1 text-[0.875rem] italic text-muted">{description}</D.Description>}
        <div className="mt-4">{children}</div>
        {/* Last in the tab order, so opening the dialog lands on its content. */}
        {close && <D.Close aria-label="Close" className="locus-icon-button absolute right-3 top-3 grid h-8 w-8 place-items-center rounded-md text-muted hover:bg-hover hover:text-text"><Icon name="close" /></D.Close>}
      </D.Content>
    </D.Portal>
  );
}
export const DialogClose = D.Close;

/** Hairline slider with an ink knob, matching the expression-list sliders. */
export function Range({ value, min, max, step, onChange, color = "var(--text)", className, label }: {
  value: number; min: number; max: number; step: number; onChange: (v: number) => void; color?: string; className?: string; label: string;
}) {
  // Radix rounds to the precision of step, which can erase a fractional
  // minimum. Give it step indices and expose the original units to AT.
  const count = (max - min) / step;
  const indexed = Number.isFinite(count) && count > 0 && count <= Number.MAX_SAFE_INTEGER;
  // A finger that lands here may be scrolling the list. Until it moves sideways or lifts without moving, the value stays
  // put; from then on the slider follows it. Handled events are ones Radix leaves alone.
  const touch = useRef<{ x: number; y: number; sliding: boolean } | null>(null);
  const tap = (e: PointerEvent<HTMLElement>) => {
    const box = e.currentTarget.getBoundingClientRect(), at = Math.min(1, Math.max(0, (e.clientX - box.left) / box.width));
    onChange(indexed ? min + Math.min(count, Math.round(at * count)) * step : min + at * (max - min));
  };
  return (
    <S.Root value={[indexed ? (value - min) / step : value]} min={indexed ? 0 : min} max={indexed ? count : max}
      step={indexed ? 1 : step} onValueChange={([v]) => onChange(indexed ? min + v * step : v)}
      onPointerDown={(e) => {
        if (e.pointerType !== "touch") return;
        touch.current = { x: e.clientX, y: e.clientY, sliding: false };
        e.preventDefault();
      }}
      onPointerMove={(e) => {
        const t = touch.current;
        if (e.pointerType !== "touch" || t?.sliding) return;
        if (t && Math.abs(e.clientX - t.x) > 6 && Math.abs(e.clientX - t.x) > Math.abs(e.clientY - t.y)) t.sliding = true;
        else e.preventDefault();
      }}
      onPointerUp={(e) => {
        const t = touch.current;
        touch.current = null;
        if (t && !t.sliding) { e.preventDefault(); if (Math.hypot(e.clientX - t.x, e.clientY - t.y) <= 6) tap(e); }
      }}
      onPointerCancel={() => { touch.current = null; }}
      className={cn("locus-range relative flex h-4 w-full touch-pan-y select-none items-center", className)}>
      <S.Track className="relative h-px grow bg-rule"><S.Range className="absolute h-full" /></S.Track>
      <S.Thumb aria-valuemin={min} aria-valuemax={max} aria-valuenow={value} className="block h-[11px] w-[11px] rounded-full outline-none focus-visible:ring-2 focus-visible:ring-[var(--highlight)] focus-visible:ring-offset-2 focus-visible:ring-offset-paper" style={{ background: color }} aria-label={label} />
    </S.Root>
  );
}

/** Move through the enabled radios with arrows, wrapping at the ends. */
export function navigateRadios(e: KeyboardEvent) {
  const delta = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
  if (!delta) return;
  const buttons = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('button[role="radio"]:not(:disabled)')];
  const index = buttons.indexOf(e.target as HTMLButtonElement);
  if (index < 0) return;
  e.preventDefault();
  const next = buttons[(index + delta + buttons.length) % buttons.length];
  next.focus();
  next.click();
}

export function Segmented<T extends string>({ value, options, onChange, className }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void; className?: string }) {
  const index = Math.max(0, options.findIndex((o) => o.value === value));
  return (
    <div role="radiogroup" aria-label={options.map(option => option.label).join(" / ")} onKeyDown={navigateRadios}
      className={cn("inline-flex rounded-[7px] border border-rule bg-paper p-[2px] text-[0.875rem]", className)}>
      {options.map((o, i) => (
        <button key={o.value} type="button" role="radio" aria-checked={o.value === value} tabIndex={i === index ? 0 : -1} aria-label={o.label} onClick={() => onChange(o.value)}
          className={cn("flex-1 rounded-[5px] px-3 py-[3px] transition-colors", o.value === value ? "bg-text text-paper" : "text-muted hover:text-text")}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Check({ checked, onChange, children, disabled, title }: { checked: boolean; onChange: (v: boolean) => void; children: ReactNode; disabled?: boolean; title?: string }) {
  return (
    <label title={title} className={cn("flex cursor-default items-center gap-2", disabled && "opacity-45")}>
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} className="h-3.5 w-3.5 accent-[var(--text)]" />
      {children}
    </label>
  );
}

/** A number typed freely: it can be empty or half typed, and settles inside its limits on Enter or on leaving. */
export function NumberInput({ value, min, max, step = 1, onChange, disabled, label }: { value: number; min: number; max: number; step?: number; onChange: (v: number) => void; disabled?: boolean; label: string }) {
  const [draft, setDraft] = useState<string | null>(null);
  const whole = (n: number) => (step === 1 ? Math.round(n) : n);
  const settle = () => {
    if (draft === null) return;
    const n = Number(draft);
    if (draft.trim() && Number.isFinite(n)) onChange(whole(Math.min(max, Math.max(min, n))));
    setDraft(null);
  };
  return (
    <label className="flex items-center gap-2">{label}
      <input type="number" min={min} max={max} step={step} value={draft ?? value} disabled={disabled} aria-label={label}
        onChange={(e) => {
          setDraft(e.target.value);
          const n = Number(e.target.value);
          if (e.target.value.trim() && n >= min && n <= max) onChange(whole(n));
        }}
        onBlur={settle} onKeyDown={(e) => { if (e.key === "Enter") settle(); }}
        className="w-[4.875rem] rounded border border-rule bg-graph px-2 py-0.5 outline-none focus:border-text disabled:opacity-50" />
    </label>
  );
}

export const IconButton = forwardRef<HTMLButtonElement, ComponentPropsWithoutRef<"button"> & { label: string; active?: boolean }>(
  ({ label, active, className, children, ...props }, ref) => (
    <button ref={ref} aria-label={label} className={cn("locus-icon-button grid h-8 w-8 place-items-center rounded-md text-muted transition-colors hover:bg-hover hover:text-text disabled:opacity-35 disabled:hover:bg-transparent aria-disabled:opacity-35 aria-disabled:hover:bg-transparent", active && "bg-hover text-text", className)} {...props}>
      {children}
    </button>
  ),
);

const PATHS: Record<string, ReactNode> = {
  expand: <path d="M9 4H4v5m11-5h5v5M4 15v5h5m11-5v5h-5" />,
  shrink: <path d="M4 9h5V4m11 5h-5V4M4 15h5v5m11-5h-5v5" />,
  undo: <><path d="M9 14 4 9l5-5" /><path d="M4 9h11a5 5 0 0 1 0 10h-3" /></>,
  redo: <><path d="m15 14 5-5-5-5" /><path d="M20 9H9a5 5 0 0 0 0 10h3" /></>,
  paste: <><path d="M9 5H5v16h14V5h-4" /><rect x="9" y="3" width="6" height="4" rx="1" /><path d="M8 12h8m-8 4h6" /></>,
  keypad: <><rect x="3" y="6" width="18" height="12" rx="2" /><path d="M7 10h.01M11 10h.01M15 10h.01M7 14h10" /></>,
  settings: <><path d="M4 7h10M18 7h2M4 17h4M12 17h8" /><circle cx="16" cy="7" r="2" /><circle cx="10" cy="17" r="2" /></>,
  export: <><path d="M12 4v11" /><path d="m7 9 5-5 5 5" /><path d="M5 15v4h14v-4" /></>,
  plus: <path d="M12 5v14M5 12h14" />,
  help: <><circle cx="12" cy="12" r="9" /><path d="M9.5 9.5a2.5 2.5 0 1 1 3.4 2.3c-.6.3-.9.8-.9 1.5v.4" /><path d="M12 16.8h.01" /></>,
  close: <path d="M6 6l12 12M18 6 6 18" />,
  eye: <><path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6S2 12 2 12Z" /><circle cx="12" cy="12" r="2.5" /></>,
  eyeOff: <><path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6S2 12 2 12Z" /><path d="M4 4l16 16" /></>,
  present: <><rect x="3" y="4" width="18" height="12" rx="1.5" /><path d="M8 20h8M12 16v4" /></>,
  play: <path d="M8 5v14l11-7Z" />,
  pause: <path d="M8 5v14M16 5v14" />,
  back: <><path d="M20 7H9l-5 5 5 5h11Z" /><path d="m12 10 4 4M16 10l-4 4" /></>,
  left: <path d="m15 6-6 6 6 6" />,
  right: <path d="m9 6 6 6-6 6" />,
  enter: <><path d="M19 6v5a3 3 0 0 1-3 3H6" /><path d="m9 10-4 4 4 4" /></>,
  chevron: <path d="m6 9 6 6 6-6" />,
  folder: <path d="M3 7h6l2 2h10v10H3Z" />,
  note: <><path d="M5 4h14v16H5Z" /><path d="M8 9h8M8 13h8M8 17h5" /></>,
  table: <><rect x="4" y="5" width="16" height="14" /><path d="M4 10h16M12 5v14" /></>,
  fx: <><path d="M5 19c3 0 2-14 6-14" /><path d="M4 11h7" /><path d="m14 10 6 7M20 10l-6 7" /></>,
};
export function Icon({ name, className }: { name: keyof typeof PATHS | string; className?: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden className={cn("h-[1.125rem] w-[1.125rem] fill-none stroke-current", className)} strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round">
      {PATHS[name]}
    </svg>
  );
}
