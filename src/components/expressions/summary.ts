import { useRef } from "react";
import { useScene } from "../../engine/scene";
import type { SceneRow } from "../../lib/types";

/** What a row's editor shows from its scene result. Geometry is replaced on every
 * camera move and refinement pass; rows re-render only when this summary changes. */
type SceneSummary = Pick<SceneRow, "value" | "error" | "missing" | "parameter" | "regression"> & {
  drawn: boolean;
  complexHelp?: "view" | "height";
  /** Why the GPU was offered this graph and declined it. */
  shaderNote?: string;
};
const sameStrings = (a: string[], b: string[]) => a === b || (a.length === b.length && a.every((x, i) => x === b[i]));
export function useSceneSummary(id: string): SceneSummary | undefined {
  const last = useRef<SceneSummary | undefined>(undefined);
  return useScene((s) => {
    const row = s.result?.rows.get(id);
    if (!row) return (last.current = undefined);
    const graph = row.graph;
    const drawn = !!graph && (!!graph.surface_mesh || Object.entries(graph).some(([k, g]) => k !== "id" && k !== "quality" && (Array.isArray(g) ? g.length > 0 : k === "data_plot" && !!g)));
    const visibleComplexFunction = row.complex_function && !s.result?.doc.styles.get(id)?.hidden;
    const complexHelp = visibleComplexFunction ? (s.result?.mode === "2d" ? "view" : drawn ? undefined : "height") : undefined;
    const prev = last.current, missing = row.missing ?? [];
    const shaderNote = graph?.shader_note ?? undefined;
    if (prev && prev.value === row.value && prev.error === row.error && prev.parameter === row.parameter
      && prev.regression === row.regression && prev.drawn === drawn && prev.complexHelp === complexHelp
      && prev.shaderNote === shaderNote && sameStrings(prev.missing, missing)) return prev;
    return (last.current = { value: row.value, error: row.error, missing, parameter: row.parameter, regression: row.regression, drawn, complexHelp, shaderNote });
  });
}
