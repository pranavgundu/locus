import { useEffect, useRef, useState } from "react";
import { MathInput } from "../Input";
import { focusMathCell } from "../Cell";
import { fields, registerField } from "../fields";
import { value as formatValue, DESCRIBED } from "../../lib/format";
import { cn, Icon } from "../ui";
import { useGraph } from "../../state/store";
import { drawsGraph, takesBounds } from "../../engine/document";
import { newTable } from "../../lib/table";
import { isAction, runAction } from "../../engine/actions";
import { sliderParts } from "../../graph/points";
import { missingBaseCase } from "../../lib/expr";
import { DEFAULT_SLIDER, afterField, expression, matrixHalves, newMatrix, nextInk, type ExpressionRow } from "../../state/model";
import { GUIDE } from "../../lib/guide";
import { neighbour } from "./navigation";
import { useSceneSummary } from "./summary";
import { MatrixEditor, MatrixView } from "./Matrix";
import { SliderControl } from "./Slider";
import { DomainControl } from "./Domain";
import { RegressionPanel } from "./Regression";
import { TableMaker } from "./Sample";

/** A bare name or nothing in front of the grid: the grid already shows the value, so it is not repeated below. */
const plainMatrix = (row: ExpressionRow) => !!row.matrix && /^([A-Za-z](_\{?\w+\}?)?=)?$/.test(row.latex.trim()) && !row.matrixAfter?.trim();
/** The editor id of the field after a row's matrix grid. */
/** Put the caret in a row's first or last matrix cell. */
function focusCell(id: string, which: "first" | "last") {
  const cells = document.querySelectorAll<HTMLElement>(`[data-matrix="${id}"] [data-cell]`);
  focusMathCell(which === "first" ? cells[0] : cells[cells.length - 1], which === "first" ? "start" : "end");
}

export function ExpressionBody({ row, error }: { row: ExpressionRow; error: string | null }) {
  const settings = useGraph((s) => s.settings);
  const scene = useSceneSummary(row.id);
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => { if (focus) fields.get(row.id)?.focus(focus.atEnd); }, [focus]);

  const slider = sliderParts(row.latex);
  const v = scene?.value;
  const literal = /^([A-Za-z](_\{?\w+\}?)?=)?(\\left[\[(][-\d.,\s]*\\right[\])]|-?[\d.]+)$/.test(row.latex.trim());
  // Definitions show what they evaluate to (`c=3×10⁸` → 300000000) unless the right side already is that value.
  const definition = /^[A-Za-z](_\{?\w+\}?)?=/.test(row.latex.trim()) && !/^[xy]=/.test(row.latex.trim());
  const showValue = (!slider || row.noSlider) && v && v.type !== "undefined" && !literal && !plainMatrix(row)
    && (!drawsGraph(row.latex, v.type) || definition || ["point", "point3", "list", "matrix", "complex", "angle", ...DESCRIBED].includes(v.type));
  const points = v?.type === "list" ? pointCount(v) : null;
  const text = !showValue ? "" : points !== null && points > 3 ? `${points} points` : formatValue(v, settings);
  // Desmos' hint for an expression in both x and y: it neither evaluates nor graphs without a relation.
  const drawn = !!scene?.drawn;
  const needsRelation = !!scene && !scene.value && !scene.error && !scene.missing?.length && !drawn && !isAction(row.latex)
    && /(^|[^a-zA-Z\\])x/.test(row.latex) && /(^|[^a-zA-Z\\])y/.test(row.latex) && !/[=<>~]|\\(?:le|ge)(?![a-zA-Z])/.test(row.latex);
  const missing = (scene?.missing ?? []).filter((m) => /^[A-Za-z](_\w+)?$/.test(m) && !["x", "y", "z", "t", "r", "theta"].includes(m));
  // A recursive definition needs somewhere to start, as Desmos points out.
  const baseCase = useGraph((s) => missingBaseCase(row.latex, () => s.rows.flatMap((r) => (r.kind === "expression" && r.id !== row.id ? [r.latex] : []))));
  const valueText = text && v ? (DESCRIBED.has(v.type) || /^\d+ points$/.test(text) ? text : `= ${text}`) : "";
  const inlineValue = valueText && v && ["number", "bool", "complex", "angle"].includes(v.type) ? valueText : "";
  const blockValue = inlineValue ? "" : valueText;

  const grab = useRef(false);
  const shared = {
    angleMode: settings.angleMode,
    placeholder: "",
    onFocus: () => { const s = useGraph.getState(); s.setActive(row.id); if (!s.selection.includes(row.id) || s.selection.length > 1) s.select(row.id, "replace"); },
    onBlur: () => useGraph.getState().active === row.id && useGraph.getState().setActive(null),
    onEnter: () => { const s = useGraph.getState(); s.insertRow(expression("", nextInk(s.rows)), row.id); },
    onMove: (dir: "up" | "down") => { const id = neighbour(row.id, dir === "up" ? -1 : 1); if (id) useGraph.getState().focusRow(id, dir === "down" ? false : true); },
  };
  // The field after a matrix grid is its own editor: it tracks its own focus, so the keypad and
  // its actions land on the cell after the grid rather than on the expression before it.
  const sharedAfter = {
    ...shared,
    onFocus: () => { const s = useGraph.getState(); s.setActive(afterField(row.id)); if (!s.selection.includes(row.id) || s.selection.length > 1) s.select(row.id, "replace"); },
    onBlur: () => useGraph.getState().active === afterField(row.id) && useGraph.getState().setActive(null),
    onChange: (latex: string) => useGraph.getState().updateRow(row.id, { matrixAfter: latex || undefined }, `type-after:${row.id}`),
  };

  return (
    <>
      <div className={cn("expression-edit-line flex min-w-0", row.matrix ? "items-center gap-1" : "items-start gap-3")}>
        <div className={row.matrix ? "min-w-[1.75rem] shrink-0" : "min-w-0 flex-1"}>
          <MathInput
            {...shared}
            value={row.latex}
            handle={registerField(row.id)}
            onChange={(latex) => useGraph.getState().updateRow(row.id, { latex }, `type:${row.id}`)}
            onTable={() => { const s = useGraph.getState(); s.replaceRow(row.id, newTable(s.rows.filter((r) => r.id !== row.id))); }}
            // The typed word becomes a grid where it stands: `tan(matrix` puts the grid inside the brackets.
            onMatrix={row.matrix ? undefined : (before, after, rows, cols) => {
              const [latex, rest] = matrixHalves(before, after);
              grab.current = true;
              useGraph.getState().updateRow(row.id, { latex, matrix: newMatrix(rows, cols), matrixAfter: rest || undefined });
            }}
            onExit={(side, deleting) => { if (row.matrix && side === "right" && !deleting) focusCell(row.id, "first"); }}
            onDeleteEmpty={() => {
              if (row.matrix) return;
              const prev = neighbour(row.id, -1) ?? neighbour(row.id, 1);
              useGraph.getState().removeRows([row.id]);
              if (prev) useGraph.getState().focusRow(prev);
            }}
          />
        </div>
        {row.matrix && <MatrixEditor row={row} grab={grab} />}
        {row.matrix && (
          <div className="min-w-[1rem] flex-1">
            <MathInput
              {...sharedAfter}
              value={row.matrixAfter ?? ""}
              handle={registerField(afterField(row.id))}
              onExit={(side) => { if (side === "left") focusCell(row.id, "last"); }}
              onDeleteEmpty={() => focusCell(row.id, "last")}
            />
          </div>
        )}
        {inlineValue && <div className={cn("expression-inline-value mt-[7px] shrink-0 whitespace-nowrap text-[15px] text-muted", row.matrix && "ml-2")}>{inlineValue}</div>}
        {scene?.shaderNote && (
          <span data-cpu-note className="mt-[9px] shrink-0 cursor-help rounded border border-rule px-1 text-[10px] leading-4 text-muted"
            title={`Drawn on the CPU because ${scene.shaderNote}.`} aria-label={`Drawn on the CPU because ${scene.shaderNote}.`}>CPU</span>
        )}
      </div>
      {slider && !row.noSlider && <SliderControl row={row} name={slider.name} value={slider.value} />}
      {scene?.parameter && takesBounds(row.latex, scene.parameter) && <DomainControl row={row} parameter={scene.parameter} />}
      {isAction(row.latex) && <ActionButton row={row} />}
      {!error && !row.matrix && !slider && <TableMaker row={row} value={v} />}
      {v?.type === "matrix" && showValue ? <MatrixView rows={v.value as number[][]} />
        : blockValue && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[15px] text-muted">{blockValue}</div>}
      {(scene?.regression || (row.regression && /\\sim|~/.test(row.latex))) && <RegressionPanel row={row} fit={scene?.regression} />}
      {error && !missing.length && row.latex.trim() && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[13px] italic text-accent">{prettyError(error)}</div>}
      {scene?.complexHelp === "view" && !error && !missing.length && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[13px]">
          <button className="rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
            onClick={() => useGraph.getState().setMode("3d")}>
            View in 3D
          </button>
        </div>
      )}
      {scene?.complexHelp === "height" && !error && !missing.length && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[13px] italic text-muted">
          For complex output, <a className="underline hover:text-text" href={`${GUIDE}complex/`} target="_blank" rel="noopener">choose a real height</a>.
        </div>
      )}
      {baseCase && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[13px]">
          <button className="rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
            onClick={() => { const s = useGraph.getState(); s.insertRow(expression(baseCase, nextInk(s.rows)), row.id, true); }}>
            Add base case
          </button>
        </div>
      )}
      {needsRelation && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[13px] italic text-muted">Try adding an equals sign to turn this into an equation.</div>}
      {missing.length > 0 && (
        <div className="-mt-0.5 mb-1 ml-0.5 flex flex-wrap items-center gap-1.5 text-[13px] text-muted">
          <span className="italic">add slider:</span>
          {missing.map((m) => (
            <button key={m} className="rounded border border-rule px-1.5 py-px italic hover:bg-hover hover:text-text"
              onClick={() => { const s = useGraph.getState(); s.insertRow(expression(`${m}=1`, nextInk(s.rows), { slider: { ...DEFAULT_SLIDER } }), row.id, false); }}>
              {m.replace(/_(\w+)/, "₍$1₎")}
            </button>
          ))}
        </div>
      )}
    </>
  );
}

function ActionButton({ row }: { row: ExpressionRow }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="-mt-0.5 mb-1 ml-0.5 flex items-center gap-2 text-[13px]">
      <button className="flex items-center gap-1 rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
        onClick={() => runAction(row).then(() => setError(null), (e) => setError(prettyError(e instanceof Error ? e.message : String(e))))}>
        <Icon name="play" className="h-3 w-3" /> Run
      </button>
      {error && <span className="italic text-accent">{error}</span>}
    </div>
  );
}

/** Engine messages, rephrased for someone typing math: no byte offsets, and a hint for the usual slips. */
const HINTS: [RegExp, string][] = [
  [/expected 'in' or '='/, "Give each “for” variable its list, like i=[1...10], separated by commas"],
  [/expected a value/, "Something is missing: an operator needs a value on both sides"],
  [/expected '\)'|expected '\]'|unbalanced|mismatched/i, "A bracket is missing its partner"],
  [/expected '='/, "Write substitutions as name=value"],
  [/too many operators|exceeded its work limit/, "This is too large to compute"],
];
function prettyError(e: string) {
  const hint = HINTS.find(([re]) => re.test(e));
  if (hint) return hint[1];
  const s = e.replace(/ in graph expression$/, "").replace(/ at byte \d+/g, "").replace(/'([^']+)'/g, "“$1”");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** All points in a (possibly nested) list, for "100 points" instead of printing them. */
function pointCount(v: { type: string; value?: unknown }): number | null {
  if (v.type === "point" || v.type === "point3") return 1;
  if (v.type !== "list") return null;
  let n = 0;
  for (const x of v.value as { type: string; value?: unknown }[]) {
    const c = pointCount(x);
    if (c === null) return null;
    n += c;
  }
  return n;
}
