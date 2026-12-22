import { useEffect, useMemo, useState } from "react";
import { engine } from "../../engine/backend";
import { useGraph } from "../../state/store";
import { definedNames, definedTwice, explain, locate, readsAsTyped } from "../../lib/explain";
import { rowSource } from "../../engine/document";
import { useScene } from "../../engine/scene";
import { functionCatalog, loadCatalog, onCatalog } from "../../lib/catalog";
import { GUIDE } from "../../lib/guide";
import type { ExpressionRow, Row } from "../../state/model";
import type { Problem as Explained } from "../../lib/explain";

/** The engine's own text for a row, so an error's byte offset can be shown against it. */
function useSource(latex: string, wanted: boolean) {
  const [source, setSource] = useState<{ latex: string; text: string } | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    engine<string>({ operation: "latex_source", latex }).then((text) => { if (live) setSource({ latex, text: text.trim() }); }, () => {});
    return () => { live = false; };
  }, [latex, wanted]);
  return source?.latex === latex ? source.text : null;
}

/** The number of the first other row that defines `name`; folders have no number. */
function definingRow(rows: Row[], name: string, self: string): number | null {
  let number = 0;
  for (const r of rows) {
    if (r.kind === "folder") continue;
    number++;
    const lefts = r.id === self ? [] : r.kind === "expression" ? [r.latex] : r.kind === "table" ? r.columns.map((c) => `${c.latex}=`) : [];
    if (definedNames(lefts).includes(name)) return number;
  }
  return null;
}

/** What is wrong with a row, worked out from the engine's own words for it (`error`) and the names it has no value for. */
export function useProblem(row: ExpressionRow, error: string | null, missing: string[]) {
  const [, refresh] = useState(0);
  useEffect(() => onCatalog(() => refresh((n) => n + 1)), []);
  const wantsNames = missing.length > 0 || !!error;
  useEffect(() => { if (wantsNames) void loadCatalog().catch(() => {}); }, [wantsNames]);
  const catalog = functionCatalog();
  const twice = definedTwice(error);
  // The other definition by its row number, counted as the list counts it.
  const other = useGraph((s) => (twice ? definingRow(s.rows, twice, row.id) : null));
  return useMemo(() => {
    if (!row.latex.trim() || !wantsNames) return null;
    const defined = definedNames(useGraph.getState().rows.flatMap((r) => (r.kind === "expression" && r.id !== row.id ? [r.latex] : [])));
    return explain(other ? error!.replace("another row", `row ${other}`) : error, { latex: row.latex, undefinedLetters: missing, defined, catalog: catalog.map((f) => f.name) });
  }, [row.id, row.latex, error, missing.join(), catalog, other]);
}

/** The id of a row's message, which its editor points to. */
export const problemId = (row: string) => `problem-${row}`;

/** The problem, in red under its row: a plain message, a did-you-mean when a name looks misspelled,
 *  where the engine stopped, and the guide page that explains it. */
export function Problem({ row, problem }: { row: ExpressionRow; problem: Explained | null }) {
  const typed = rowSource(row);
  // `(1,2),(3,4)` reaches the engine inside brackets the row does not show.
  const sent = useScene((s) => s.result?.doc.expressions.find((e) => e.id === row.id)?.source);
  const byte = problem?.byte === undefined ? undefined : problem.byte - (sent === `\\left[${typed}\\right]` ? 1 : 0);
  const source = useSource(typed, byte !== undefined);
  const at = source && byte !== undefined && byte >= 0 && readsAsTyped(source, typed) ? locate(source, byte) : null;
  if (!problem || (!problem.message && !problem.typos.length)) return null;
  return (
    <div data-problem id={problemId(row.id)} className="-mt-0.5 mb-0.5 ml-0.5 text-[0.8125rem] italic text-accent">
      {problem.message && <div>{problem.message}</div>}
      {problem.typos.map((t) => (
        <div key={t.word} data-typo={t.word}>“{t.word}” isn't {t.call ? "a function" : "a name"} Locus knows. Did you mean “{t.suggestion}”?</div>
      ))}
      {at && <div data-position className="font-mono not-italic text-muted">{at.before}<span className="text-accent">▸</span>{at.after}</div>}
      {problem.guide && <a className="underline hover:text-text" href={`${GUIDE}${problem.guide}`} target="_blank" rel="noopener">See the guide</a>}
    </div>
  );
}
