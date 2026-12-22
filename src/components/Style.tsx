import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { DEFAULT_INEQUALITY_FILL, INK_NAMES, INKS, LABEL_ANCHORS, PLAY_SPEEDS, POINT_SHAPES, type Color, type ExpressionRow, type LabelAnchor, type PlayMode, type PointShape } from "../state/model";
import { useGraph } from "../state/store";
import { useScene } from "../engine/scene";
import { css } from "../graph/colors";
import { MAX_CONTOURS } from "../graph/contours";
import { sliderParts } from "../graph/points";
import { extendableTo3d } from "../engine/document";
import { actionParts, checkClick, isAction } from "../engine/actions";
import { colorFieldError, prettyError } from "../lib/explain";
import { ShowWhenField } from "./Condition";
import { Check, cn, Icon, Popover, PopoverAnchor, PopoverTrigger, PopoverContent, Range, navigateRadios } from "./ui";

/** The default point radius follows the line thickness, as the renderer draws it. */
export const defaultPointSize = (lineWidth: number) => 4.5 + (lineWidth - 2.5) * 0.6;

const PLAY_MODE_LABELS: Record<PlayMode, [string, string]> = {
  loop: ["↻", "Loop: start over at the maximum"],
  bounce: ["⇄", "Back and forth"],
  once: ["→|", "Play once"],
  forever: ["→∞", "Keep going past the maximum"],
};

/** One of Desmos' point marks, drawn the way the graph draws it. */
export function PointShapeIcon({ shape, color, className }: { shape: PointShape; color: string; className?: string }) {
  const stroke = { stroke: color, strokeWidth: 2.2, strokeLinecap: "round" as const, fill: "none" };
  const body = {
    point: <circle cx="10" cy="10" r="5" fill={color} />,
    open: <circle cx="10" cy="10" r="4.6" {...stroke} />,
    cross: <path d="M5.5 5.5l9 9M14.5 5.5l-9 9" {...stroke} />,
    square: <rect x="5.5" y="5.5" width="9" height="9" fill={color} />,
    plus: <path d="M10 4.5v11M4.5 10h11" {...stroke} />,
    triangle: <path d="M10 4.2l6 10.4H4z" fill={color} />,
    diamond: <path d="M10 3.8l6.2 6.2-6.2 6.2-6.2-6.2z" fill={color} />,
    star: <path d="M10 3.5l1.9 4.2 4.6.5-3.4 3.1 1 4.5L10 13.5l-4.1 2.3 1-4.5-3.4-3.1 4.6-.5z" fill={color} />,
  }[shape];
  return <svg viewBox="0 0 20 20" className={className}>{body}</svg>;
}

const Section = ({ children }: { children: ReactNode }) => <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[0.8125rem] italic text-muted">{children}</div>;

/** The label's angle. A draft holds what is being typed, since `-` or an empty field is not a number yet. */
function LabelAngle({ value, onChange }: { value: number; onChange: (v: number) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <input type="number" value={draft ?? value} step={15} aria-label="Label angle in degrees" onFocus={(e) => e.target.select()}
      onChange={(e) => {
        setDraft(e.target.value);
        const v = Number(e.target.value);
        if (e.target.value.trim() !== "" && Number.isFinite(v)) onChange(v);
      }}
      onBlur={() => setDraft(null)}
      onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
      className="w-16 rounded border border-rule bg-graph px-1 text-right outline-none focus:border-text" />
  );
}

/** The menu scrolls, and a message below its edge would go unseen. */
const intoView = (e: HTMLElement | null) => e?.scrollIntoView({ block: "nearest" });
const FieldError = ({ children }: { children: ReactNode }) => <div role="alert" ref={intoView} className="mt-1 text-[0.75rem] italic text-accent">{children}</div>;

/** What would stop an On click entry from running, said before the point is clicked. */
function useClickError(click: string | undefined, open: boolean): string | null {
  const rows = useGraph((s) => (open && click?.trim() ? s.rows : null));
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    setFailure(null);
    const text = click?.trim();
    if (!rows || !text || !isAction(text)) return;
    let live = true;
    const wait = setTimeout(() => checkClick(text).then((problem) => { if (live) setFailure(problem && prettyError(problem)); }), 400);
    return () => { live = false; clearTimeout(wait); };
  }, [rows, click]);
  const unnamed = useMemo(() => {
    const text = click?.trim();
    if (!rows || !text || isAction(text)) return null;
    const plain = (name: string) => name.replace(/\\operatorname|[\\{}\s]/g, "");
    const named = rows.some((r) => r.kind === "expression" && plain(actionParts(r.latex).name ?? "") === plain(text));
    return named ? null : `No action row is named “${text}”. Write an action such as a->a+2, or name a row that has one`;
  }, [rows, click]);
  return unnamed ?? failure;
}

/** Beside the expression list, level with the row, so the menu covers neither the row nor its neighbours. Where there
 *  is no room for it there (a phone), it opens from the row's number. */
function besideList(id: string) {
  const row = document.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"]`)?.getBoundingClientRect();
  if (!row) return new DOMRect();
  const room = window.innerWidth - row.right >= MENU_WIDTH + 24;
  return new DOMRect(row.left, row.top, room ? row.width : GUTTER_WIDTH, row.height);
}
const MENU_WIDTH = 268, GUTTER_WIDTH = 38;

/** Ink, line style, thickness, opacity and visibility for one row, or every selected row. */
export function StylePopover({ row, open, onOpenChange, children }: { row: ExpressionRow; open: boolean; onOpenChange: (o: boolean) => void; children: ReactNode }) {
  const mode3d = useGraph(s => s.mode === "3d");
  const decimalComma = useGraph(s => s.settings.decimalComma);
  // Every row renders one of these: subscribe to numbers and flags only, so a
  // selection change or a refined tile does not re-render the whole list.
  const targetCount = useGraph((s) => (s.selection.includes(row.id) && s.selection.length > 1 ? s.selection.length : 1));
  const apply = (patch: Partial<ExpressionRow>, coalesce?: string) => {
    const s = useGraph.getState();
    const targets = s.selection.includes(row.id) && s.selection.length > 1 ? s.selection : [row.id];
    s.commit((st) => ({ rows: st.rows.map((r) => (targets.includes(r.id) && r.kind === "expression" ? { ...r, ...patch } : r)) }), coalesce);
  };
  const isCustom = !INKS.includes(row.color as (typeof INKS)[number]);
  // Point and fill options appear for rows that draw points or shaded regions.
  const shape = useScene((s) => {
    const graph = s.result?.rows.get(row.id)?.graph;
    if (!graph) return 0;
    return 1 | (graph.points.length > 0 || (graph.points3d?.length ?? 0) > 0 ? 2 : 0)
      | (graph.inequality_mesh.length > 0 || graph.polygon_mesh.length > 0 ? 4 : 0) | (graph.surface_mesh ? 8 : 0)
      | (graph.segments.length > 0 || graph.contours.length > 0 || graph.inequality_mesh.length > 0 ? 16 : 0)
      | ((graph.field_segments?.length ?? 0) > 0 ? 32 : 0);
  });
  const drawsPoints = !!(shape & 1) && (!!(shape & 2) || !!row.label?.trim());
  const drawsFill = !!(shape & 4);
  // Arrows of a vector or slope field are always solid; only their thickness is a choice.
  const arrowsOnly = !!(shape & 32) && !(shape & 16);
  const surface = mode3d && !!(shape & 8);
  // Desmos 3D offers this for curves and regions in x and y; the box disappears once the row mentions z.
  const extendable = mode3d && extendableTo3d(row.latex) && (!!row.extend3d || (!!(shape & 1) && !(shape & 8) && !!(shape & 16)));
  const slider = !!sliderParts(row.latex, decimalComma) && !row.noSlider;
  const speed = row.playSpeed ?? 1;
  const slower = PLAY_SPEEDS.filter(s => s < speed).at(-1);
  const faster = PLAY_SPEEDS.find(s => s > speed);
  const colorError = useScene((s) => (row.colorField?.trim() ? colorFieldError(s.result?.rows.get(row.id)?.error) : null));
  const clickError = useClickError(row.click, open);
  const anchor = useRef({ getBoundingClientRect: () => besideList(row.id) });
  const pointSize = row.pointSize ?? defaultPointSize(row.lineWidth);
  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverAnchor virtualRef={anchor} />
      <PopoverTrigger asChild>{children}</PopoverTrigger>
      <PopoverContent data-command="style" side="right" align="start" aria-label="Expression style" className="w-[268px]">
        {targetCount > 1 && <div className="mb-2 text-[0.8125rem] italic text-muted">{targetCount} rows selected</div>}
        <div className="flex flex-wrap gap-2 pointer-coarse:gap-1" role="group" aria-label="Color">
          {[...INKS, ...(isCustom ? [row.color] : [])].map((c) => (
            <button key={c} aria-label={INK_NAMES[c as keyof typeof INK_NAMES] ?? c} title={INK_NAMES[c as keyof typeof INK_NAMES]} aria-pressed={row.color === c} onClick={() => apply({ color: c as Color })}
              className={cn("h-[26px] w-[26px] rounded-full pointer-coarse:h-[35px] pointer-coarse:w-[35px] forced-color-adjust-none shadow-[inset_0_0_0_1px_rgb(0_0_0/0.1)]", row.color === c && "ring-[1.5px] ring-text ring-offset-2 ring-offset-paper")}
              style={{ background: css(c as Color) }} />
          ))}
        </div>
        <button className="mt-2.5 flex w-full items-center justify-between" onClick={() => apply({ hidden: !row.hidden })}>
          <span>{row.hidden ? "Show on graph" : "Hide from graph"}</span>
          <Icon name={row.hidden ? "eyeOff" : "eye"} className="text-muted" />
        </button>
        {extendable && <div className="mt-3"><Check checked={!!row.extend3d} onChange={(on) => apply({ extend3d: on || undefined })}>Extend to 3D</Check></div>}
        <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[0.8125rem] italic text-muted">{surface ? "Surface" : "Line"}</div>
        {!mode3d && !arrowsOnly && <div className="flex gap-1.5">
          {(["solid", "dashed", "dotted"] as const).map((style) => (
            <button key={style} aria-label={style} aria-pressed={row.lineStyle === style} onClick={() => apply({ lineStyle: style })}
              className={cn("grid flex-1 place-items-center rounded-[5px] border px-2 py-1.5", row.lineStyle === style ? "border-text bg-hover" : "border-rule hover:bg-hover")}>
              <svg viewBox="0 0 40 10" className="h-2.5 w-full" style={{ stroke: css(row.color), strokeWidth: 2.4 }}>
                <line x1="3" y1="5" x2="37" y2="5" strokeLinecap="round" strokeDasharray={style === "dashed" ? "6 4" : style === "dotted" ? "0.1 4.5" : undefined} />
              </svg>
            </button>
          ))}
        </div>}
        {!surface && <div className="my-2.5 flex items-center justify-between gap-4">
          <span>Thickness</span>
          <Range className="w-[120px]" label="Thickness" value={row.lineWidth} min={1} max={8} step={0.5} onChange={(v) => apply({ lineWidth: v }, `width:${row.id}`)} />
        </div>}
        <div className="my-2.5 flex items-center justify-between gap-4">
          <span>Opacity</span>
          <Range className="w-[120px]" label="Opacity" value={row.opacity} min={0.1} max={1} step={0.05} onChange={(v) => apply({ opacity: v }, `opacity:${row.id}`)} />
        </div>
        <div className="my-2.5 flex items-center justify-between gap-4">
          <span>Contours</span>
          <span className="flex items-center gap-2">
            <Range className="w-[100px]" label="Contours" value={row.contours ?? 0} min={0} max={MAX_CONTOURS} step={1} onChange={(v) => apply({ contours: v || undefined }, `contours:${row.id}`)} />
            <span className="w-5 text-right text-[0.8125rem] italic text-muted" aria-label="Contour line count">{row.contours ?? 0}</span>
          </span>
        </div>
        <div className="my-2.5 flex items-center justify-between gap-4">
          <span>Vertical lines</span>
          <span className="flex items-center gap-2">
            <Range className="w-[100px]" label="Vertical lines" value={row.verticalContours ?? 0} min={0} max={MAX_CONTOURS} step={1} onChange={(v) => apply({ verticalContours: v || undefined }, `vertical:${row.id}`)} />
            <span className="w-5 text-right text-[0.8125rem] italic text-muted" aria-label="Vertical line count">{row.verticalContours ?? 0}</span>
          </span>
        </div>
        {drawsFill && (
          <div className="my-2.5 flex items-center justify-between gap-4">
            <span>Fill</span>
            <Range className="w-[120px]" label="Fill opacity" value={row.fillOpacity ?? DEFAULT_INEQUALITY_FILL} min={0} max={1} step={0.02} onChange={(v) => apply({ fillOpacity: v }, `fill:${row.id}`)} />
          </div>
        )}
        {drawsPoints && <>
          <Section>Points</Section>
          <div className="grid grid-cols-8 gap-1" role="radiogroup" aria-label="Point style" onKeyDown={navigateRadios}>
            {POINT_SHAPES.map((shape) => (
              <button key={shape} role="radio" aria-checked={(row.pointStyle ?? "point") === shape} tabIndex={(row.pointStyle ?? "point") === shape ? 0 : -1} aria-label={`${shape} points`} onClick={() => apply({ pointStyle: shape === "point" ? undefined : shape })}
                className={cn("grid h-7 place-items-center rounded-[5px] border", (row.pointStyle ?? "point") === shape ? "border-text bg-hover" : "border-rule hover:bg-hover")}>
                <PointShapeIcon shape={shape} color={css(row.color)} className="h-4 w-4" />
              </button>
            ))}
          </div>
          <div className="my-2.5 flex items-center justify-between gap-4">
            <span>Size</span>
            <Range className="w-[120px]" label="Point size" value={pointSize} min={1.5} max={16} step={0.5} onChange={(v) => apply({ pointSize: v }, `pointsize:${row.id}`)} />
          </div>
          <div className="my-2.5 flex items-center justify-between gap-4">
            <span>Opacity</span>
            <Range className="w-[120px]" label="Point opacity" value={row.pointOpacity ?? row.opacity} min={0} max={1} step={0.05} onChange={(v) => apply({ pointOpacity: v }, `pointopacity:${row.id}`)} />
          </div>
          <div className="flex flex-col gap-1.5">
            <Check checked={!!row.pointOutline} onChange={(v) => apply({ pointOutline: v || undefined })}>Outline</Check>
            <Check checked={!row.hidePoints} onChange={(v) => apply({ hidePoints: v ? undefined : true })}>Show points</Check>
            <Check checked={!!row.connectPoints} onChange={(v) => apply({ connectPoints: v || undefined })}>Join points with lines</Check>
          </div>
        </>}
        {slider && <>
          <Section>Playback</Section>
          <div className="flex items-center justify-between gap-2">
            <div className="flex gap-1" role="radiogroup" aria-label="Play mode" onKeyDown={navigateRadios}>
              {(Object.keys(PLAY_MODE_LABELS) as PlayMode[]).map((mode) => (
                <button key={mode} role="radio" aria-checked={(row.playMode ?? "loop") === mode} tabIndex={(row.playMode ?? "loop") === mode ? 0 : -1} aria-label={PLAY_MODE_LABELS[mode][1]} title={PLAY_MODE_LABELS[mode][1]}
                  onClick={() => apply({ playMode: mode === "loop" ? undefined : mode })}
                  className={cn("h-7 min-w-7 rounded-[5px] border px-1 text-[0.8125rem]", (row.playMode ?? "loop") === mode ? "border-text bg-hover" : "border-rule text-muted hover:bg-hover")}>
                  {PLAY_MODE_LABELS[mode][0]}
                </button>
              ))}
            </div>
            <div className="flex shrink-0 items-center text-[0.8125rem]" role="group" aria-label="Play speed">
              <button aria-label="Slower" disabled={slower === undefined} onClick={() => apply({ playSpeed: slower })} className="h-6 w-6 rounded hover:bg-hover disabled:opacity-40">−</button>
              <span className="w-10 text-center italic text-muted">{Number((row.playSpeed ?? 1).toPrecision(4))}×</span>
              <button aria-label="Faster" disabled={faster === undefined} onClick={() => apply({ playSpeed: faster })} className="h-6 w-6 rounded hover:bg-hover disabled:opacity-40">+</button>
            </div>
          </div>
        </>}
        <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[0.8125rem] italic text-muted">Color field</div>
        <input value={row.colorField ?? ""} placeholder="C   or   rgb(25x, 0, 255)" aria-label="Color field: an expression in x, y and z that returns a color" spellCheck={false} aria-invalid={!!colorError}
          onChange={(e) => apply({ colorField: e.target.value || undefined }, `colorfield:${row.id}`)}
          className="w-full rounded border border-rule bg-graph px-1.5 py-0.5 outline-none placeholder:text-muted focus:border-text" />
        {colorError && <FieldError>{colorError}</FieldError>}
        <div className="mt-1 text-[0.75rem] italic text-muted">Paints the graph by position. Name a row such as C=rgb(x,y,z), or write the color here.</div>
        <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[0.8125rem] italic text-muted">Show when</div>
        <ShowWhenField row={row} />
        <div className="mt-1 text-[0.75rem] italic text-muted">Draws only while this is true, such as a &gt; 2 or 1 &lt; t &lt; 5. Sliders and actions that change its variables show and hide it.</div>
        <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[0.8125rem] italic text-muted">Point label</div>
        <input value={row.label ?? ""} placeholder="({x:.2f}, {y:.2f})" aria-label="Point label template"
          onChange={(e) => apply({ label: e.target.value }, `label:${row.id}`)}
          className="w-full rounded border border-rule bg-graph px-1.5 py-0.5 outline-none placeholder:text-muted focus:border-text" />
        <div className="mt-1 text-[0.75rem] italic text-muted">{mode3d ? "{x}, {y}, {z}" : "{x}, {y}"}{", {n}; {x:.2f} for fixed decimals; ${a} for any value"}</div>
        {!!row.label?.trim() && <>
          <div className="mt-2 flex items-start justify-between gap-3">
            <div className="grid grid-cols-3 gap-0.5" role="radiogroup" aria-label="Label position" onKeyDown={navigateRadios}>
              {LABEL_ANCHORS.map((anchor) => {
                const current = (row.labelAnchor ?? "auto") === "auto" ? "above-right" : row.labelAnchor;
                return (
                  <button key={anchor} role="radio" aria-checked={current === anchor} tabIndex={current === anchor ? 0 : -1} aria-label={`Label ${anchor}`} onClick={() => apply({ labelAnchor: anchor === "above-right" ? undefined : anchor as LabelAnchor })}
                    className={cn("grid h-5 w-5 place-items-center rounded-[4px]", current === anchor ? "bg-text" : "hover:bg-hover")}>
                    <span className={cn("block h-1.5 w-1.5 rounded-full", current === anchor ? "bg-paper" : "bg-muted/60")} />
                  </button>
                );
              })}
            </div>
            <div className="flex flex-1 flex-col gap-1.5">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[0.8125rem]">Size</span>
                <Range className="w-[90px]" label="Label size" value={row.labelSize ?? 1} min={0.5} max={3} step={0.1} onChange={(v) => apply({ labelSize: v === 1 ? undefined : v }, `labelsize:${row.id}`)} />
              </div>
              <label className="flex items-center justify-between gap-2 text-[0.8125rem]">
                <span>Angle</span>
                <LabelAngle value={row.labelAngle ?? 0} onChange={(v) => apply({ labelAngle: v || undefined }, `labelangle:${row.id}`)} />
              </label>
            </div>
          </div>
          <div className="mt-2 flex flex-col gap-1.5">
            <Check checked={!row.labelNoOutline} onChange={(v) => apply({ labelNoOutline: v ? undefined : true })}>Text outline</Check>
            <Check checked={!!row.labelOnHover} onChange={(v) => apply({ labelOnHover: v || undefined })}>Show only on hover</Check>
          </div>
        </>}
        <div className="mb-1.5 mt-3 border-t border-rule-2 pt-2.5 text-[0.8125rem] italic text-muted">On click</div>
        <input value={row.click ?? ""} placeholder="I   or   a->a+2" aria-label="Action run when the point is clicked" spellCheck={false} aria-invalid={!!clickError}
          onChange={(e) => apply({ click: e.target.value || undefined }, `click:${row.id}`)}
          className="w-full rounded border border-rule bg-graph px-1.5 py-0.5 outline-none placeholder:text-muted focus:border-text" />
        {clickError && <FieldError>{clickError}</FieldError>}
        <div className="mt-1 text-[0.75rem] italic text-muted">Name an action row such as I=a-&gt;a+2, or write an action.</div>
        {sliderParts(row.latex, decimalComma) && (
          <button className="mt-2.5 flex w-full items-center justify-between border-t border-rule-2 pt-2.5" onClick={() => apply({ noSlider: !row.noSlider, playing: false })}>
            <span>{row.noSlider ? "Show as slider" : "Keep as a constant"}</span>
            <span className="text-[0.8125rem] italic text-muted">{row.noSlider ? "constant" : "slider"}</span>
          </button>
        )}
      </PopoverContent>
    </Popover>
  );
}
