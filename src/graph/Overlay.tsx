import { pointLabelLayout, traceLabelPlace } from "./guides";
import { labelWidth } from "./grid";
import type { Rect } from "./captions";
import { type GraphPoint } from "../lib/points";
import type { Pt } from "../lib/types";
import { useGraph } from "../state/store";
import { type ExpressionRow } from "../state/model";
import { type ImagePlacement } from "./images";

export type Label = { x: number; y: number; text: string; kind?: string; color?: string; feature?: GraphPoint;
  /** Set clear of the finger that asked for it. */ lift?: boolean; /** Stands under the dot, because the point's own label is above it. */ below?: boolean };

function labelPlacement(row: ExpressionRow, text: string, at: Pt, width: number, height: number): React.CSSProperties {
  const { size, x, y, dx, dy, angle } = pointLabelLayout(row, { ...at, width, height, text: labelWidth(text, 15 * (row.labelSize ?? 1)) });
  return { fontSize: size, lineHeight: 1.2, transformOrigin: "0 0",
    transform: `rotate(${angle}rad) translate(calc(${x * 100}% + ${dx}px), calc(${y * 100}% + ${dy}px))` };
}

type PointLabelItem = Pt & { text: string; row: ExpressionRow };
/** DOM overlays positioned from the view. Subscribing here keeps pan/zoom renders out of Plot2D. */
export function Overlay({ part, size, controls, images, pointLabels, labels }: { controls?: { current: Rect | null }; part: "back" | "front" | "labels"; size: { current: { width: number; height: number } }; images: ImagePlacement[]; pointLabels: PointLabelItem[]; labels: Label[] }) {
  const view = useGraph((s) => s.view);
  // Re-render when the panel resizes (the view alone does not change then, e.g. without lockAspect).
  useGraph((s) => s.graphSize);
  const { width, height } = size.current;
  if (!(width > 0)) return null;
  const sx = width / (view.xMax - view.xMin), sy = height / (view.yMax - view.yMin);
  const cx = view.xMin + (view.xMax - view.xMin) / 2, cy = view.yMin + (view.yMax - view.yMin) / 2;
  const toScreen = (p: Pt) => ({ x: width / 2 + (p.x - cx) * sx, y: height / 2 - (p.y - cy) * sy });
  const image = (im: ImagePlacement) => {
    const s = toScreen(im);
    const w = Math.abs(im.width) * sx, h = Math.abs(im.height) * sy;
    return (
      <img key={im.row.id} src={im.row.src} alt={im.row.name} draggable={false}
        className="pointer-events-none absolute max-w-none select-none"
        style={{ left: s.x - w / 2, top: s.y - h / 2, width: w, height: h, opacity: im.opacity,
          transform: `rotate(${-im.angle}rad) scale(${Math.sign(im.width)}, ${Math.sign(im.height)})` }} />
    );
  };
  if (part === "back") return <>{images.filter((im) => !im.row.foreground).map(image)}</>;
  if (part === "front") return <>{images.filter((im) => im.row.foreground).map(image)}</>;
  return (
    <>
      {pointLabels.map((l, i) => {
        const s = toScreen(l);
        if (s.x < -50 || s.y < -20 || s.x > width + 50 || s.y > height + 20) return null;
        return (
          <div key={`p${i}`} className="pointer-events-none absolute whitespace-nowrap text-text"
            style={{ left: s.x, top: s.y, ...labelPlacement(l.row, l.text, s, width, height), textShadow: l.row.labelNoOutline ? undefined : "0 0 3px var(--graph), 0 0 3px var(--graph), 0 0 6px var(--graph)" }}>{l.text}</div>
        );
      })}
      {labels.map((l, i) => {
        const s = toScreen(l);
        const text = labelWidth(l.text, 15) + (l.kind ? 6 + labelWidth(l.kind, 15, true) : 0);
        const { left, top } = traceLabelPlace(s, text, width, height, { lift: l.lift, below: l.below, avoid: controls?.current });
        return (
          <div key={i} className="pointer-events-none absolute whitespace-nowrap text-[0.9375rem] text-text"
            style={{ left, top, textShadow: "0 0 3px var(--graph), 0 0 3px var(--graph), 0 0 6px var(--graph)" }}>
            {l.text}{l.kind ? <i className="ml-1.5 text-muted">{l.kind}</i> : null}
          </div>
        );
      })}
    </>
  );
}
