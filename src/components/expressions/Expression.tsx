import { flushSync } from "react-dom";
import { useEffect, useRef, useState } from "react";
import { MathInput } from "../Input";
import { focusMathCell } from "../Cell";
import { fields, registerField } from "../fields";
import { value as formatValue, variable, DESCRIBED } from "../../lib/format";
import { cn, Icon } from "../ui";
import { useGraph } from "../../state/store";
import { drawsGraph, rowSource } from "../../engine/document";
import { resultFormat } from "../../lib/decimals";
import { usesTouchKeypad } from "../mobile";
import { newTable, unfinishedFit } from "../../lib/table";
import { isAction, runAction } from "../../engine/actions";
import { sliderParts } from "../../graph/points";
import { missingBaseCase } from "../../lib/expr";
import { DEFAULT_SLIDER, afterField, expression, matrixHalves, newMatrix, nextInk, type ExpressionRow } from "../../state/model";
import { GUIDE } from "../../lib/guide";
import { definesBuiltIn, nameLatex, prettyError, sliderOffers } from "../../lib/explain";
import { Problem, problemId, useProblem } from "./Problem";
import { neighbour, removeEmptyRow } from "./navigation";
import { useSceneSummary } from "./summary";
import { MatrixEditor, MatrixView } from "./Matrix";
import { SliderControl } from "./Slider";
import { DomainControl, boundedParameter } from "./Domain";
import { RegressionPanel } from "./Regression";
import { TableMaker } from "./Sample";
import { pasteCells, pasteLines } from "./clipboard";

/** A bare name or nothing in front of the grid: the grid already shows the value, so it is not repeated below. */
const plainMatrix = (row: ExpressionRow) => !!row.matrix && /^([A-Za-z](_\{?\w+\}?)?=)?$/.test(row.latex.trim()) && !row.matrixAfter?.trim();
/** The editor id of the field after a row's matrix grid. */
/** Put the caret in a row's first or last matrix cell. */
function focusCell(id: string, which: "first" | "last") {
  const cells = document.querySelectorAll<HTMLElement>(`[data-matrix="${id}"] [data-cell]`);
  focusMathCell(which === "first" ? cells[0] : cells[cells.length - 1], which === "first" ? "start" : "end");
}

/** Sliders for the names a row still needs, under it in the order they are offered, as one undo step. */
function addSliders(row: ExpressionRow, names: string[]) {
  const s = useGraph.getState();
  // Sliders added for this row before stay above the new ones.
  let after = row.id;
  for (const r of s.rows.slice(s.rows.findIndex((r) => r.id === row.id) + 1)) {
    const name = r.kind === "expression" && r.folder === row.folder && r.slider ? sliderParts(r.latex)?.name : undefined;
    if (!name || !row.latex.includes(name)) break;
    after = r.id;
  }
  s.commit((st) => {
    const rows = [...st.rows], added: ExpressionRow[] = [];
    for (const name of names) added.push(expression(`${nameLatex(name)}=1`, nextInk([...rows, ...added]), { slider: { ...DEFAULT_SLIDER }, folder: row.folder }));
    rows.splice(rows.findIndex((r) => r.id === after) + 1, 0, ...added);
    return { rows };
  });
  // The button is gone, so the caret returns to the row; on a phone that would open the keypad.
  if (!usesTouchKeypad()) s.focusRow(row.id);
}

/** `y=` a number, with none of the letters a graph varies over. */
function constantLine(latex: string) {
  const right = /^\s*y\s*=([^=<>~]*)$/.exec(latex)?.[1];
  return !!right && /\d/.test(right) && !/\\(?:theta|sim|to|le|ge)(?![A-Za-z])/.test(right)
    && !/[xyztr]/.test(right.replace(/\\operatorname\{[^{}]*\}|\\[A-Za-z]+|_\{[^{}]*\}|_\w/g, " "));
}

/** An engine name as it is written: `alpha_1` is α with a subscript 1. */
function Name({ name }: { name: string }) {
  const { base, sub } = variable(name);
  return <>{base}{sub && <sub>{sub}</sub>}</>;
}

/** `error` is the engine's own text; `number` is what the row is called on screen. */
export function ExpressionBody({ row, number, error }: { row: ExpressionRow; number: string; error: string | null }) {
  const settings = useGraph((s) => s.settings);
  const scene = useSceneSummary(row.id, row.latex);
  const focus = useGraph((s) => (s.focus?.id === row.id ? s.focus : null));
  useEffect(() => { if (focus) fields.get(row.id)?.focus(focus.atEnd); }, [focus]);

  const slider = sliderParts(row.latex, settings.decimalComma);
  const v = scene?.value;
  const literal = /^([A-Za-z](_\{?\w+\}?)?=)?(\\left[\[(][-\d.,\s]*\\right[\])]|-?[\d.]+)$/.test(row.latex.trim());
  // Definitions show what they evaluate to (`c=3×10⁸` → 300000000) unless the right side already is that value.
  const definition = /^[A-Za-z](_\{?\w+\}?)?=/.test(row.latex.trim()) && !/^[xy]=/.test(row.latex.trim());
  const showValue = (!slider || row.noSlider) && v && !literal && !plainMatrix(row)
    && (!drawsGraph(row.latex, v.type) || definition || ["undefined", "point", "point3", "list", "matrix", "complex", "angle", ...DESCRIBED].includes(v.type));
  const points = v?.type === "list" ? pointCount(v) : null;
  const text = !showValue ? "" : points !== null && points > 3 ? `${points} points` : formatValue(v, resultFormat(rowSource(row), settings, useGraph.getState().rows));
  // Desmos' hint for an expression in both x and y: it neither evaluates nor graphs without a relation.
  const drawn = !!scene?.drawn;
  const needsRelation = !!scene && !scene.value && !scene.error && !scene.missing?.length && !drawn && !isAction(row.latex)
    && /(^|[^a-zA-Z\\])x/.test(row.latex) && /(^|[^a-zA-Z\\])y/.test(row.latex) && !/[=<>~]|\\(?:le|ge)(?![a-zA-Z])/.test(row.latex);
  // `y=1/0` has no value to show, and nothing is drawn in any view.
  const undefinedLine = !!scene?.complete && !drawn && !error && !scene.value && !scene.missing?.length && constantLine(row.latex);
  const parameter = boundedParameter(row, scene?.parameter);
  // Bounds that cannot be read stop the whole row; the message belongs beside them.
  const badBounds = !!row.domain && !!parameter && !!error && /variable name after 'for'|comprehension variable|expected 'in' or '='/i.test(error);
  const problem = useProblem(row, badBounds ? null : error, scene?.missing ?? []);
  const wrong = !!problem?.message || !!problem?.typos.length;
  const missing = sliderOffers(scene?.missing ?? [], row.latex, problem?.typos ?? []);
  // A recursive definition needs somewhere to start, as Desmos points out.
  const baseCase = useGraph((s) => missingBaseCase(row.latex, () => s.rows.flatMap((r) => (r.kind === "expression" && r.id !== row.id ? [r.latex] : []))));
  const valueText = text && v ? (DESCRIBED.has(v.type) || /^\d+ points$/.test(text) ? text : `= ${text}`) : "";
  const inlineValue = valueText && v && ["number", "bool", "complex", "angle", "undefined"].includes(v.type) ? valueText : "";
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
    onChange: (latex: string, run: number) => useGraph.getState().updateRow(row.id, { matrixAfter: latex || undefined }, `type-after:${row.id}:${run}`),
  };

  return (
    <>
      <div className={cn("expression-edit-line flex min-w-0", row.matrix ? "items-center gap-1" : "items-start gap-3")}>
        <div className={row.matrix ? "min-w-[1.75rem] shrink-0" : "min-w-0 flex-1"}>
          <MathInput
            {...shared}
            label={`Expression ${number}`}
            invalid={wrong || badBounds}
            describedBy={wrong ? problemId(row.id) : undefined}
            value={row.latex}
            handle={registerField(row.id)}
            // The next frame of a playing slider would overwrite what is typed into its row.
            onChange={(latex, run) => useGraph.getState().updateRow(row.id, { latex, ...(row.playing && { playing: false }) }, `type:${row.id}:${run}`)}
            onTable={() => {
              const s = useGraph.getState(), table = newTable(s.rows.filter((r) => r.id !== row.id));
              flushSync(() => s.replaceRow(row.id, table));
              // Typing goes on in the first cell.
              focusMathCell(document.querySelector<HTMLElement>(`[data-row="${table.id}"] [data-cell="0:0"]`));
            }}
            // The typed word becomes a grid where it stands: `tan(matrix` puts the grid inside the brackets.
            onMatrix={row.matrix ? undefined : (before, after, rows, cols) => {
              const [latex, rest] = matrixHalves(before, after);
              grab.current = true;
              useGraph.getState().updateRow(row.id, { latex, matrix: newMatrix(rows, cols), matrixAfter: rest || undefined });
            }}
            onExit={(side, deleting) => { if (row.matrix && side === "right" && !deleting) focusCell(row.id, "first"); }}
            onLines={(latex, more) => pasteLines(row.id, { latex }, more)}
            onCells={(cells) => pasteCells(row.id, cells)}
            onDeleteEmpty={() => { if (!row.matrix) removeEmptyRow(row.id); }}
          />
        </div>
        {row.matrix && <MatrixEditor row={row} grab={grab} />}
        {row.matrix && (
          <div className="min-w-[1rem] flex-1">
            <MathInput
              {...sharedAfter}
              label={`Expression ${number}, after the matrix`}
              value={row.matrixAfter ?? ""}
              handle={registerField(afterField(row.id))}
              onExit={(side) => { if (side === "left") focusCell(row.id, "last"); }}
              onLines={(latex, more) => pasteLines(row.id, { matrixAfter: latex || undefined }, more)}
              onCells={(cells) => pasteCells(row.id, cells)}
              onDeleteEmpty={() => focusCell(row.id, "last")}
            />
          </div>
        )}
        {inlineValue && <div className={cn("expression-inline-value mt-[7px] shrink-0 whitespace-nowrap text-[0.9375rem] text-muted", row.matrix && "ml-2")}>{inlineValue}</div>}
      </div>
      {slider && !row.noSlider && !definesBuiltIn(error) && <SliderControl row={row} name={slider.name} value={slider.value} />}
      {parameter && <DomainControl row={row} parameter={parameter} failed={badBounds} />}
      {isAction(row.latex) && <ActionButton row={row} />}
      {!error && !row.matrix && !slider && <TableMaker row={row} value={v} />}
      {v?.type === "matrix" && showValue ? <MatrixView rows={v.value as number[][]} source={rowSource(row)} />
        : blockValue && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[0.9375rem] text-muted">{blockValue}</div>}
      {(scene?.regression || (row.regression && /\\sim|~/.test(row.latex))) && <RegressionPanel row={row} fit={scene?.regression} />}
      {unfinishedFit(row.latex) && <div data-fit-hint className="-mt-0.5 mb-0.5 ml-0.5 text-[0.8125rem] italic text-muted">Type a model after ~, like m<i>x</i><sub>1</sub>+b.</div>}
      <Problem row={row} problem={problem} />
      {undefinedLine && <div data-undefined className="-mt-0.5 mb-0.5 ml-0.5 text-[0.8125rem] italic text-muted">The right side is undefined, so there is nothing to draw.</div>}
      {(scene?.complexHelp === "view" || scene?.solid) && !error && !missing.length && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[0.8125rem]">
          <button className="rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
            onClick={() => useGraph.getState().setMode("3d")}>
            View in 3D
          </button>
        </div>
      )}
      {scene?.complexHelp === "height" && !error && !missing.length && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[0.8125rem] italic text-muted">
          For complex output, <a className="underline hover:text-text" href={`${GUIDE}complex/`} target="_blank" rel="noopener">choose a real height</a>.
        </div>
      )}
      {baseCase && (
        <div className="-mt-0.5 mb-1 ml-0.5 text-[0.8125rem]">
          <button className="rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
            onClick={() => { const s = useGraph.getState(); s.insertRow(expression(baseCase, nextInk(s.rows)), row.id, true); }}>
            Add base case
          </button>
        </div>
      )}
      {needsRelation && <div className="-mt-0.5 mb-0.5 ml-0.5 text-[0.8125rem] italic text-muted">Try adding an equals sign to turn this into an equation.</div>}
      {missing.length > 0 && (
        <div className="-mt-0.5 mb-1 ml-0.5 flex flex-wrap items-center gap-1.5 text-[0.8125rem] text-muted">
          <span className="italic">add slider:</span>
          {missing.map((m) => (
            <button key={m} className="rounded border border-rule px-1.5 py-px italic hover:bg-hover hover:text-text"
              aria-label={`Add slider ${m}`} onClick={() => addSliders(row, [m])}>
              <Name name={m} />
            </button>
          ))}
          {missing.length > 1 && (
            <button className="rounded border border-rule px-1.5 py-px italic hover:bg-hover hover:text-text" aria-label="Add all sliders" onClick={() => addSliders(row, missing)}>all</button>
          )}
        </div>
      )}
    </>
  );
}

function ActionButton({ row }: { row: ExpressionRow }) {
  // An error belongs to the text that was run: editing the row clears it.
  const [failed, setFailed] = useState<{ latex: string; message: string } | null>(null);
  const error = failed?.latex === row.latex ? failed.message : null;
  return (
    <div className="-mt-0.5 mb-1 ml-0.5 flex items-center gap-2 text-[0.8125rem]">
      <button className="flex items-center gap-1 rounded border border-rule px-2 py-0.5 italic text-muted hover:bg-hover hover:text-text"
        onClick={() => runAction(row).then(() => setFailed(null), (e) => setFailed({ latex: row.latex, message: prettyError(e instanceof Error ? e.message : String(e)) }))}>
        <Icon name="play" className="h-3 w-3" /> Run
      </button>
      {error && <span className="italic text-accent">{error}</span>}
    </div>
  );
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
