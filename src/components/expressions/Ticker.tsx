import { useEffect, useState } from "react";
import { MathInput } from "../Input";
import { registerField } from "../fields";
import { Icon, IconButton } from "../ui";
import { useGraph } from "../../state/store";

/** The graph's ticker: an action run over and over while it plays, at most once per interval. */
export function TickerBar() {
  const ticker = useGraph((s) => s.settings.ticker);
  const interval = useGraph((s) => s.settings.tickerInterval);
  const running = useGraph((s) => s.tickerRunning);
  const error = useGraph((s) => s.tickerError);
  // Text being typed; null shows the stored value. An empty or invalid draft leaves the stored value alone.
  const [draft, setDraft] = useState<string | null>(null);
  useEffect(() => setDraft(null), [interval]);
  if (ticker === null) return null;
  const set = (patch: { ticker?: string | null; tickerInterval?: number }, key?: string) =>
    useGraph.getState().commit((s) => ({ settings: { ...s.settings, ...patch } }), key);
  return (
    <div className="border-b border-rule-2 bg-[color-mix(in_srgb,var(--highlight)_4%,transparent)]">
      <div className="flex items-center gap-2 px-2 py-1.5">
        <IconButton label={running ? "Pause ticker" : "Play ticker"} active={running} disabled={!running && !ticker.trim()}
          onClick={() => useGraph.setState({ tickerRunning: !running, tickerError: null })}>
          <Icon name={running ? "pause" : "play"} />
        </IconButton>
        <span className="text-[0.8125rem] italic text-muted">Ticker</span>
        <div className="min-w-0 flex-1 rounded border border-rule bg-graph px-1.5">
          <MathInput value={ticker} placeholder="a→a+1" handle={registerField("ticker")} onChange={(latex) => set({ ticker: latex }, "ticker")} />
        </div>
        <IconButton label="Remove ticker" onClick={() => { useGraph.setState({ tickerRunning: false }); set({ ticker: null }); }}><Icon name="close" /></IconButton>
      </div>
      <label className="flex items-center gap-2 px-2 pb-1.5 pl-[46px] text-[0.8125rem] text-muted">
        every
        <input type="number" min={0} step={10} value={draft ?? interval} aria-label="Ticker interval in milliseconds"
          onChange={(e) => {
            setDraft(e.target.value);
            const v = Number(e.target.value);
            if (e.target.value.trim() !== "" && Number.isFinite(v) && v >= 0) set({ tickerInterval: v }, "tickerInterval");
          }}
          onBlur={() => setDraft(null)}
          onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
          className="w-16 rounded border border-rule bg-graph px-1 text-right text-text outline-none focus:border-text" />
        ms (0: every frame)
      </label>
      {error && <div role="alert" className="px-2 pb-1.5 pl-[46px] text-[0.8125rem] italic text-accent">{error}</div>}
    </div>
  );
}
