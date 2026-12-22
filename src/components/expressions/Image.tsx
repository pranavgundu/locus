import { useEffect, useRef } from "react";
import { humanizeError } from "../../lib/errors";
import { MathInput } from "../Input";

import { cn, Icon, IconButton, Tip } from "../ui";
import { useGraph } from "../../state/store";
import { useScene } from "../../engine/scene";
import { IMAGE_FIELDS, type ImageField, type ImageRow } from "../../state/model";
import { imageFieldId } from "../../engine/document";

const IMAGE_LABELS: Record<ImageField, string> = { center: "center", width: "width", height: "height", angle: "angle", opacity: "opacity" };

/** A placed picture: its placement fields are expressions, so they can follow sliders. */
export function ImageBody({ row, hidden }: { row: ImageRow; hidden: boolean }) {
  const errors = useScene((s) => IMAGE_FIELDS.map((f) => {
    const r = s.result?.rows.get(imageFieldId(row.id, f));
    return r?.error && row[f].trim() ? `${IMAGE_LABELS[f]}: ${humanizeError(r.error)}` : null;
  }).filter(Boolean).join("; "));
  // An image has no editor of its own to type in, so its number takes the keyboard.
  const body = useRef<HTMLDivElement>(null);
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => { if (focus) body.current?.closest("[data-row]")?.querySelector<HTMLElement>(".expression-gutter")?.focus({ preventScroll: true }); }, [focus]);
  const update = (patch: Partial<ImageRow>, key?: string) => useGraph.getState().updateRow(row.id, patch, key);
  return (
    <div ref={body} className="py-1">
      <div className="flex items-center gap-2">
        <img src={row.src} alt="" className={cn("h-10 w-10 shrink-0 rounded border border-rule object-contain", hidden && "opacity-40")} />
        <input value={row.name} aria-label="Image name" onChange={(e) => update({ name: e.target.value }, `image:${row.id}:name`)}
          className="min-w-0 flex-1 bg-transparent py-1 text-[0.9375rem] italic text-muted outline-none focus:text-text" />
        <Tip label={row.foreground ? "Drawn over graphs" : "Drawn under graphs"}>
          <button className={cn("rounded px-1.5 py-0.5 text-[0.75rem] text-muted hover:bg-hover hover:text-text", row.foreground && "text-text")}
            onClick={() => update({ foreground: !row.foreground || undefined })}>{row.foreground ? "front" : "back"}</button>
        </Tip>
        <IconButton label={row.hidden ? "Show image" : "Hide image"} className="h-7 w-7" onClick={() => update({ hidden: !row.hidden })}>
          <Icon name={row.hidden ? "eyeOff" : "eye"} className="h-4 w-4" />
        </IconButton>
      </div>
      <div className="mt-1 grid grid-cols-[auto_1fr] items-center gap-x-2 gap-y-0.5 text-[0.8125rem] text-muted">
        {IMAGE_FIELDS.map((f) => (
          <label key={f} className="contents">
            <span className="italic">{IMAGE_LABELS[f]}</span>
            <div className="min-w-0 rounded border border-rule bg-graph px-1.5">
              <MathInput value={row[f]} onChange={(latex, run) => update({ [f]: latex }, `image:${row.id}:${f}:${run}`)} />
            </div>
          </label>
        ))}
      </div>
      {errors && <div role="alert" className="mt-1 text-[0.8125rem] italic text-accent">{errors}</div>}
    </div>
  );
}
