import { useGraph } from "../../state/store";
import { boundLatex, boundText } from "../../engine/document";
import { DEFAULT_DOMAIN, type ExpressionRow, type ParametricDomain } from "../../state/model";
import { BoundInput } from "./Bound";

export function DomainControl({ row, parameter }: { row: ExpressionRow; parameter: string }) {
  const d = row.domain ?? DEFAULT_DOMAIN;
  const name = parameter === "theta" ? "θ" : parameter;
  const bound = (key: keyof ParametricDomain) => (text: string) =>
    useGraph.getState().updateRow(row.id, { domain: { ...d, [key]: boundLatex(text) || DEFAULT_DOMAIN[key] } });
  return (
    <div className="mb-1 ml-0.5 mt-0.5 flex items-center gap-1 text-[13px] text-muted" aria-label="Parameter bounds">
      <BoundInput value={boundText(d.min)} onCommit={bound("min")} label={`${name} minimum`} />
      <span>≤ <i>{name}</i> ≤</span>
      <BoundInput value={boundText(d.max)} onCommit={bound("max")} label={`${name} maximum`} />
    </div>
  );
}
