import { regression as formatRegression, variable, num } from "../../lib/format";
import { Check, cn, Menu, MenuContent, MenuItem, MenuTrigger } from "../ui";
import { useGraph } from "../../state/store";
import { isIdentifier } from "../../engine/document";
import { FIT_MODELS, followsTemplate, isFitModel, regressionLatex, residualLatex, type FitModel } from "../../lib/table";
import type { Regression } from "../../lib/types";
import { expression, type ExpressionRow, type TableRow } from "../../state/model";

const small = "rounded px-1 text-[13px] hover:bg-hover hover:text-text disabled:opacity-40 disabled:hover:bg-transparent";

/** A variable name set like math: italic base with a real subscript, Greek upright. */
function Var({ name }: { name: string }) {
  const { base, sub, greek } = variable(name);
  return <>{greek ? base : <i>{base}</i>}{sub && <sub>{sub}</sub>}</>;
}

function RegressionFit({ fit }: { fit: ReturnType<typeof formatRegression> }) {
  return (
    <div>
      {fit.params.map((p, i) => <span key={i}><Var name={p.name} /> = {p.value},{"  "}</span>)}
      {fit.fit.label} = {fit.fit.value}
    </div>
  );
}

/** Results and controls under a `~` row: model, statistics, residuals, log mode and exports. */
export function RegressionPanel({ row, fit }: { row: ExpressionRow; fit?: Regression }) {
  const settings = useGraph((s) => s.settings);
  const rows = useGraph((s) => s.rows);
  const meta = row.regression;
  const templated = followsTemplate(row);
  const residual = meta?.residualVariable ?? fit?.residual_variable;
  const input = meta?.x ?? fit?.input_variable ?? undefined;
  const plotted = !!meta?.residualsRow && rows.some((r) => r.id === meta.residualsRow);
  const table = meta?.x === undefined ? undefined : rows.find((r): r is TableRow => r.kind === "table" && r.columns[0]?.latex === meta.x);
  const columns = table?.columns.slice(1).filter((c) => isIdentifier(c.latex)) ?? [];
  const patch = (regression: NonNullable<ExpressionRow["regression"]>, latex = row.latex) =>
    useGraph.getState().updateRow(row.id, { latex, regression });

  const choose = (patchOf: { template?: FitModel; y?: string }) => {
    if (!meta || meta.x === undefined || meta.y === undefined || meta.index === undefined) return;
    const template = patchOf.template ?? (isFitModel(meta.template) ? meta.template : "Linear");
    const y = patchOf.y ?? meta.y;
    patch({ ...meta, template, y }, regressionLatex(meta.x, y, template, meta.index));
  };
  const togglePlot = (on: boolean) => {
    const s = useGraph.getState();
    if (!on) { if (meta?.residualsRow) s.removeRows([meta.residualsRow]); return; }
    if (!input || !residual) return;
    const points = expression(`\\left(${residualLatex(input)},${residualLatex(residual)}\\right)`, row.color, { folder: row.folder });
    s.commit((st) => {
      const next = [...st.rows];
      next.splice(next.findIndex((r) => r.id === row.id) + 1, 0, points);
      return { rows: next.map((r) => r.id === row.id && r.kind === "expression" ? { ...r, regression: { ...r.regression, residualVariable: residual, residualsRow: points.id } } : r) };
    });
  };

  const plain = { ...settings, fractions: false };
  return (
    <div className="mb-1 ml-0.5 space-y-1 text-[14px] text-muted" aria-label={fit ? "Regression results" : "Regression controls"}>
      {meta?.y !== undefined && (
        <div className="flex flex-wrap items-center gap-1.5">
          <Menu>
            <MenuTrigger asChild><button aria-label="Regression model" className={cn(small, "border border-rule")}>{templated ? `${meta.template} regression` : "Custom regression"} ▾</button></MenuTrigger>
            <MenuContent align="start">{FIT_MODELS.map((model) => <MenuItem key={model} onSelect={() => choose({ template: model })}>{model}</MenuItem>)}</MenuContent>
          </Menu>
          {columns.length > 1 && (
            <Menu>
              <MenuTrigger asChild><button aria-label="Regression column" className={cn(small, "border border-rule")}>{meta.y} ▾</button></MenuTrigger>
              <MenuContent align="start">{columns.map((c) => <MenuItem key={c.id} onSelect={() => choose({ y: c.latex })}>{c.latex}</MenuItem>)}</MenuContent>
            </Menu>
          )}
        </div>
      )}
      {fit && <>
        <RegressionFit fit={formatRegression(fit, settings)} />
        <div className="text-[13px]">RMSE = {num(fit.rmse, plain)}, {fit.sample_count} observations{fit.is_linear ? ", exact solution" : ""}</div>
        {!fit.converged && <div className="text-[13px] italic text-accent">Fit did not converge. Try a different model, or restrict the parameters, e.g. {"{1<b<5}"}.</div>}
      </>}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[13px]">
        {fit && residual && <span>Residuals <Var name={residual} /></span>}
        {fit && residual && input && <Check checked={plotted} onChange={togglePlot}>Plot</Check>}
        <Check checked={!!meta?.logMode} onChange={(logMode) => patch({ ...meta, logMode })}>Log mode</Check>
      </div>
      {fit && <div className="flex flex-wrap gap-x-2">
        <button className={small} disabled={!fit.export_source} title="Insert the fitted model as y = …"
          onClick={() => { if (fit?.export_source) useGraph.getState().insertRow(expression(`y=${fit.export_source}`, row.color, { folder: row.folder }), row.id); }}>Export to expression list</button>
        {templated && meta && <button className={small} title="Detach from the template so the model can be edited freely"
          onClick={() => patch({ ...meta, template: undefined })}>Export as custom regression</button>}
      </div>}
    </div>
  );
}
