import { useEffect, useState } from "react";
import { ExpressionList } from "./expressions/List";
import { TooltipProvider } from "./ui";
import { Plot2D } from "../graph/Plane";
import { LazyPlot3D } from "../graph/Lazy";
import { startSceneSync, useScene } from "../engine/scene";
import { useSliderPlayback, useTicker } from "../engine/loops";
import { useGraph } from "../state/store";
import { subscribeNotice } from "../lib/notice";
import { shareBase, shareFragment } from "../io/share";
import type { EmbedMode } from "../lib/embed";

/** The page when a graph is embedded in another site: just the graph, which can still be panned and
 *  zoomed, with a link that opens it in Locus. `?embed=list` adds the expression list beside it where
 *  there is room, so sliders can be moved. Nothing is saved: an embed leaves no graph or history in
 *  the visitor's browser. */
export function Embed({ options }: { options: EmbedMode }) {
  const mode = useGraph((s) => s.mode);
  const failure = useScene((s) => s.failure);
  const [notice, setNotice] = useState<string | null>(null);
  const [width, setWidth] = useState(innerWidth);
  useEffect(() => startSceneSync(), []);
  useSliderPlayback();
  useTicker();
  useEffect(() => subscribeNotice(setNotice), []);
  useEffect(() => {
    const resize = () => setWidth(innerWidth);
    addEventListener("resize", resize);
    return () => removeEventListener("resize", resize);
  }, []);
  const withList = options.list && width >= 560;

  const open = async (event: React.MouseEvent) => {
    event.preventDefault();
    const made = await shareFragment();
    window.open("error" in made ? shareBase() : `${shareBase()}#${made.fragment}`, "_blank", "noopener");
  };

  return (
    <TooltipProvider>
      <div className="grid h-full" data-embed style={{ gridTemplateColumns: withList ? "minmax(220px, 38%) minmax(0, 1fr)" : "minmax(0, 1fr)" }}>
        {withList && <aside aria-label="Expressions" style={{ gridArea: "auto" }} className="min-h-0 min-w-0 overflow-hidden border-r border-rule bg-paper"><ExpressionList /></aside>}
        <main data-plot style={{ gridArea: "auto" }} className="relative min-h-0 min-w-0">
          {mode === "2d" ? <Plot2D /> : <LazyPlot3D />}
          {(notice || failure) && <div role="alert" className="absolute left-2 top-2 z-10 max-w-[80%] rounded border border-rule bg-chrome px-3 py-1.5 text-[0.8125rem] italic text-accent">{notice ?? `The calculation engine stopped: ${failure}`}</div>}
          <a href={shareBase()} onClick={(e) => { void open(e); }} target="_blank" rel="noopener"
            className="absolute bottom-2 right-2 z-10 rounded border border-rule bg-chrome px-2 py-0.5 text-[0.75rem] italic text-muted no-underline shadow-[0_1px_3px_rgb(0_0_0/0.08)] hover:bg-hover hover:text-text">
            Open in Locus ↗
          </a>
        </main>
      </div>
    </TooltipProvider>
  );
}
