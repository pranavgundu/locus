import { Component, type ErrorInfo, type ReactNode } from "react";
import { serializeGraph } from "../io/files";
import { useGraph } from "../state/store";

type Props = {
  /** What to show once something below has thrown. `reset` tries the children again. */
  fallback: (error: Error, reset: () => void) => ReactNode;
  /** Changing this clears a caught error, so editing a broken row gives it another try. */
  resetKey?: unknown;
  children: ReactNode;
};

/** Catches an error thrown while rendering its children, so one bad row or a failed typeset
 *  does not leave the whole page blank. The graph lives in the store, outside React, so it
 *  is still there to save or edit once something has crashed. */
export class Boundary extends Component<Props, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: unknown) {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }
  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Locus: a component crashed", error, info.componentStack);
  }
  componentDidUpdate(prev: Props) {
    if (this.state.error && prev.resetKey !== this.props.resetKey) this.setState({ error: null });
  }
  reset = () => this.setState({ error: null });
  render() {
    return this.state.error ? this.props.fallback(this.state.error, this.reset) : this.props.children;
  }
}

/** Download the graph as it is in memory, bypassing the components that failed. */
function downloadGraph() {
  const file = new Blob([serializeGraph()], { type: "application/json" });
  const url = URL.createObjectURL(file);
  const title = useGraph.getState().title.trim().replace(/[\\/:*?"<>|\x00-\x1f]+/g, "-").slice(0, 80) || "graph";
  const link = Object.assign(document.createElement("a"), { href: url, download: `${title}.locus.json` });
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** The whole page failed: say so plainly, and keep the user's work reachable. */
export function crashScreen(error: Error, reset: () => void) {
  const button = "mt-3 mr-2 rounded border px-3 py-1";
  return (
    <div role="alert" className="grid h-full place-items-center p-6 text-center">
      <div className="max-w-md">
        <h1 className="text-lg font-semibold">Something went wrong</h1>
        <p className="mt-2 text-sm text-muted">Your graph is still in memory. Download it before reloading.</p>
        <pre className="mt-2 max-h-32 overflow-auto whitespace-pre-wrap text-left text-xs text-muted">{error.message}</pre>
        <button className={button} onClick={downloadGraph}>Download graph</button>
        <button className={button} onClick={reset}>Try again</button>
        <button className={button} onClick={() => location.reload()}>Reload</button>
      </div>
    </div>
  );
}

/** One row failed: the others keep working, and the row can be removed or fixed. */
export function rowCrash(id: string, text: string) {
  return function RowCrash(error: Error) {
    return (
      <div role="alert" data-row-crashed={id} className="border-b border-rule-2 p-3 text-sm">
        <div className="font-semibold text-accent">This row could not be shown</div>
        <div className="mt-1 break-words text-xs text-muted">{error.message}</div>
        {text ? <code className="mt-1 block break-all text-xs">{text}</code> : null}
        <button className="mt-2 rounded border px-2 py-0.5 text-xs" onClick={() => useGraph.getState().removeRows([id])}>Delete row</button>
      </div>
    );
  };
}
