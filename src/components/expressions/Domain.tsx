import { useEffect, useState } from "react";
import { useGraph } from "../../state/store";
import { boundLatex, boundText, takesBounds } from "../../engine/document";
import { evaluateNumericInput } from "../../engine/numbers";
import { sliderParts } from "../../graph/points";
import { definedNames } from "../../lib/explain";
import { DEFAULT_DOMAIN, type ExpressionRow, type ParametricDomain } from "../../state/model";
import { BoundInput } from "./Bound";

/** The parameter a bounded curve runs over. The engine names it; when the bounds themselves stop the row it cannot, so it is
 *  read from the row, in the engine's order of preference. */
export function boundedParameter(row: ExpressionRow, found: string | undefined): string | null {
  if (found) return takesBounds(row.latex, found) ? found : null;
  if (!row.domain) return null;
  const defined = definedNames(useGraph.getState().rows.flatMap((r) => (r.kind === "expression" ? [r.latex] : [])));
  return ["t", "u", "v", "c", "theta"].find((name) => !defined.includes(name) && takesBounds(row.latex, name)) ?? null;
}

/** What is wrong with a curve's bounds, when they are what stops it. */
function useBoundProblem(row: ExpressionRow, name: string, failed: boolean): string | null {
  const rows = useGraph((s) => (failed ? s.rows : null));
  const settings = useGraph((s) => s.settings);
  const [found, setFound] = useState<string | null>(null);
  const { min, max } = row.domain ?? DEFAULT_DOMAIN;
  useEffect(() => {
    setFound(null);
    if (!rows) return;
    const scope: Record<string, number> = {};
    for (const r of rows) {
      const parts = r.kind === "expression" ? sliderParts(r.latex, settings.decimalComma) : null;
      if (parts) scope[parts.name] = parts.value;
    }
    let live = true;
    void Promise.all([min, max].map((b) => evaluateNumericInput(b, settings, scope))).then(([lo, hi]) => {
      if (!live) return;
      const bad = lo === null ? min : hi === null ? max : null;
      setFound(bad !== null ? `The bound “${boundText(bad)}” is not a number`
        : lo! >= hi! ? `The first bound of ${name} must be less than the second` : null);
    });
    return () => { live = false; };
  }, [rows, settings, min, max, name]);
  return failed ? found : null;
}

export function DomainControl({ row, parameter, failed }: { row: ExpressionRow; parameter: string; failed: boolean }) {
  const d = row.domain ?? DEFAULT_DOMAIN;
  const name = parameter === "theta" ? "θ" : parameter;
  const problem = useBoundProblem(row, name, failed);
  const bound = (key: keyof ParametricDomain) => (text: string) =>
    useGraph.getState().updateRow(row.id, { domain: { ...d, [key]: boundLatex(text) || DEFAULT_DOMAIN[key] } });
  return (
    <>
      <div className="mb-1 ml-0.5 mt-0.5 flex items-center gap-1 text-[0.8125rem] text-muted" role="group" aria-label="Parameter bounds">
        <BoundInput value={boundText(d.min)} onCommit={bound("min")} label={`${name} minimum`} />
        <span>≤ <i>{name}</i> ≤</span>
        <BoundInput value={boundText(d.max)} onCommit={bound("max")} label={`${name} maximum`} />
      </div>
      {problem && <div role="alert" data-bound-problem className="-mt-0.5 mb-0.5 ml-0.5 text-[0.8125rem] italic text-accent">{problem}</div>}
    </>
  );
}
