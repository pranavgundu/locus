import { useRef } from "react";
import { useScene } from "../../engine/scene";
import type { SceneRow, Value } from "../../lib/types";

/** What a row's editor shows from its scene result. Geometry is replaced on every
 * camera move and refinement pass; rows re-render only when this summary changes. */
type SceneSummary = Pick<SceneRow, "value" | "error" | "missing" | "parameter" | "regression"> & {
  drawn: boolean;
  /** Sampling has finished, so an empty graph means nothing to draw. */
  complete: boolean;
  /** Something that only 3D shows, while the graph is in 2D. */
  solid: boolean;
  complexHelp?: "view" | "height";
};
/** A value with a z coordinate, or a list of them. */
const spatial = (v: Value | null | undefined): boolean => v?.type === "point3" || (v?.type === "list" && Array.isArray(v.value) && v.value.length > 0 && spatial(v.value[0] as Value));
const sameStrings = (a: string[], b: string[]) => a === b || (a.length === b.length && a.every((x, i) => x === b[i]));
/** `z=x^2+y^2` and other relations that use z, which 2D neither draws nor evaluates. */
function inSpace(latex: string) {
  if (!/[=<>]|\\(?:le|ge)(?![A-Za-z])/.test(latex) || /^\s*[A-Za-z](?:_\{?\w+\}?)?\\left\(/.test(latex)) return false;
  return /z/.test(latex.replace(/\\operatorname\{[^{}]*\}|\\[A-Za-z]+|_\{[^{}]*\}|_\w/g, " "));
}
export function useSceneSummary(id: string, latex: string): SceneSummary | undefined {
  const last = useRef<SceneSummary | undefined>(undefined);
  return useScene((s) => {
    const row = s.result?.rows.get(id);
    if (!row) return (last.current = undefined);
    const graph = row.graph, missing = row.missing ?? [];
    const drawn = !!graph && (!!graph.surface_mesh || Object.entries(graph).some(([k, g]) => k !== "id" && k !== "quality" && (Array.isArray(g) ? g.length > 0 : k === "data_plot" && !!g)));
    const complete = graph?.quality === "complete";
    const flat = s.result?.mode === "2d" && !s.result.doc.styles.get(id)?.hidden;
    const solid = flat && (spatial(row.value) || !!graph && !!(graph.surface_mesh || graph.surface_triangles?.length || graph.space_segments?.length || graph.points3d?.length)
      || !graph && !row.value && !row.error && !missing.length && !!latex && inSpace(latex));
    const visibleComplexFunction = row.complex_function && !s.result?.doc.styles.get(id)?.hidden;
    const complexHelp = visibleComplexFunction ? (s.result?.mode === "2d" ? "view" : drawn ? undefined : "height") : undefined;
    const prev = last.current;
    if (prev && prev.value === row.value && prev.error === row.error && prev.parameter === row.parameter
      && prev.regression === row.regression && prev.drawn === drawn && prev.complexHelp === complexHelp && prev.solid === solid && prev.complete === complete
      && sameStrings(prev.missing, missing)) return prev;
    return (last.current = { value: row.value, error: row.error, missing, parameter: row.parameter, regression: row.regression, drawn, solid, complete, complexHelp });
  });
}
