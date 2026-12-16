import { useEffect, useMemo, useState } from "react";
import { engine } from "../../engine/backend";
import { useGraph } from "../../state/store";
import { definedNames, explain, locate } from "../../lib/explain";
import { functionCatalog, loadCatalog, onCatalog } from "../../lib/catalog";
import { GUIDE } from "../../lib/guide";
import type { ExpressionRow } from "../../state/model";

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

/** What is wrong with a row, in red under it: a plain message, a did-you-mean when a name looks misspelled,
 *  where the engine stopped, and the guide page that explains it. */
export function Problem({ row, error, missing }: { row: ExpressionRow; error: string | null; missing: string[] }) {
  const [, refresh] = useState(0);
  useEffect(() => onCatalog(() => refresh((n) => n + 1)), []);
  const wantsNames = missing.length > 0 || !!error;
  useEffect(() => { if (wantsNames) void loadCatalog().catch(() => {}); }, [wantsNames]);
  const catalog = functionCatalog();
  const problem = useMemo(() => {
    if (!row.latex.trim() || !wantsNames) return null;
    const defined = definedNames(useGraph.getState().rows.flatMap((r) => (r.kind === "expression" && r.id !== row.id ? [r.latex] : [])));
    return explain(error, { latex: row.latex, undefinedLetters: missing, defined, catalog: catalog.map((f) => f.name) });
  }, [row.id, row.latex, error, missing.join(), catalog]);
  const source = useSource(row.latex, problem?.byte !== undefined);
  const at = source && problem?.byte !== undefined ? locate(source, problem.byte) : null;
  if (!problem || (!problem.message && !problem.typos.length)) return null;
  return (
    <div data-problem className="-mt-0.5 mb-0.5 ml-0.5 text-[13px] italic text-accent">
      {problem.message && <div>{problem.message}</div>}
      {problem.typos.map((t) => (
        <div key={t.word} data-typo={t.word}>“{t.word}” isn't {t.call ? "a function" : "a name"} Locus knows. Did you mean “{t.suggestion}”?</div>
      ))}
      {at && <div data-position className="font-mono not-italic text-muted">{at.before}<span className="text-accent">▸</span>{at.after}</div>}
      {problem.guide && <a className="underline hover:text-text" href={`${GUIDE}${problem.guide}`} target="_blank" rel="noopener">See the guide</a>}
    </div>
  );
}
