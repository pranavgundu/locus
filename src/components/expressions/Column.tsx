import { INK_NAMES, INKS, POINT_SHAPES, type Color, type TableColumn } from "../../state/model";
import { css } from "../../graph/colors";
import { PointShapeIcon, defaultPointSize } from "../Style";
import { Check, cn, Popover, PopoverContent, PopoverTrigger, Range, navigateRadios } from "../ui";

/** The dot in a column's header: its color, and a menu for how the column's points look. */
export function ColumnStyle({ column, name, onChange }: { column: TableColumn; name: string; onChange: (patch: Partial<TableColumn>, coalesce?: string) => void }) {
  const color = css(column.color), mark = column.pointStyle ?? "point";
  const swatches: Color[] = (INKS as readonly string[]).includes(column.color) ? [...INKS] : [...INKS, column.color];
  return (
    <Popover>
      <PopoverTrigger aria-label={`Style of ${name}`} title="Color, mark and size"
        className="-m-1.5 grid h-[22px] w-[22px] shrink-0 place-items-center rounded-full pointer-coarse:h-9 pointer-coarse:w-7">
        <span className="h-2.5 w-2.5 rounded-full" style={{ background: column.hidden ? "transparent" : color, boxShadow: `inset 0 0 0 1.5px ${color}` }} />
      </PopoverTrigger>
      <PopoverContent side="bottom" align="start" aria-label={`Style of ${name}`} className="w-[268px]">
        <div className="flex flex-wrap gap-2 pointer-coarse:gap-1" role="group" aria-label="Color">
          {swatches.map((c) => {
            const label = INK_NAMES[c as keyof typeof INK_NAMES] ?? c;
            return <button key={c} aria-label={label} title={label} aria-pressed={column.color === c} onClick={() => onChange({ color: c })}
              className={cn("h-[26px] w-[26px] rounded-full pointer-coarse:h-9 pointer-coarse:w-9 forced-color-adjust-none shadow-[inset_0_0_0_1px_rgb(0_0_0/0.1)]", column.color === c && "ring-[1.5px] ring-text ring-offset-2 ring-offset-paper")}
              style={{ background: css(c) }} />;
          })}
        </div>
        <div className="mt-3 grid grid-cols-8 gap-1" role="radiogroup" aria-label="Point style" onKeyDown={navigateRadios}>
          {POINT_SHAPES.map((shape) => (
            <button key={shape} role="radio" aria-checked={mark === shape} tabIndex={mark === shape ? 0 : -1} aria-label={`${shape} points`}
              onClick={() => onChange({ pointStyle: shape === "point" ? undefined : shape })}
              className={cn("grid h-7 place-items-center rounded-[5px] border", mark === shape ? "border-text bg-hover" : "border-rule hover:bg-hover")}>
              <PointShapeIcon shape={shape} color={color} className="h-4 w-4" />
            </button>
          ))}
        </div>
        <div className="my-2.5 flex items-center justify-between gap-4">
          <span>Size</span>
          <Range className="w-[120px]" label="Point size" value={column.pointSize ?? defaultPointSize(2.5)} min={1.5} max={16} step={0.5} onChange={(v) => onChange({ pointSize: v }, `pointsize:${column.id}`)} />
        </div>
        <Check checked={!column.hidden} onChange={(shown) => onChange({ hidden: !shown })}>Show points</Check>
      </PopoverContent>
    </Popover>
  );
}
