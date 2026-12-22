import { useEffect, useState } from "react";
import { useScene, stopScene } from "../engine/scene";
import { useGraph } from "../state/store";
import { engineLoading } from "../engine/backend";
import { nextTick, slowStatus } from "../engine/slow";

/** Says so when the graph is taking a while, with a way out. Appears after SLOW_AFTER_MS of one stretch of work. */
export function SlowNotice() {
  const busy = useScene((s) => s.busy), since = useScene((s) => s.since), stopped = useScene((s) => s.stopped);
  const mode = useGraph((s) => s.mode);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const wait = nextTick({ busy, since, stopped }, performance.now());
    if (wait === null) return;
    const timer = setTimeout(() => setTick((n) => n + 1), wait);
    return () => clearTimeout(timer);
  }, [busy, since, stopped, tick]);
  const status = slowStatus({ busy, since, stopped, loading: engineLoading() }, performance.now(), mode);
  if (status.phase === "idle") return null;
  return (
    <div role="status" data-slow={status.phase} className="absolute bottom-3 left-3 z-10 flex max-w-[min(420px,calc(100%-24px))] items-start gap-3 rounded-lg border border-rule bg-chrome px-3 py-2 text-[0.8125rem] shadow-[0_1px_4px_rgb(0_0_0/0.08)]">
      <div className="min-w-0">
        <div className="italic">{status.phase === "slow" ? `Still drawing… ${status.seconds} s` : status.phase === "loading" ? "Loading the calculation engine…" : "Stopped"}</div>
        <div className="text-muted">{status.hint}</div>
      </div>
      {status.phase === "slow" && <button onClick={stopScene} className="shrink-0 rounded border border-rule px-2 py-0.5 hover:bg-hover">Stop</button>}
    </div>
  );
}
