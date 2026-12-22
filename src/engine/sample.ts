import { engine } from "./backend";
import { buildDocument } from "./document";
import { functionHead, numberLatex, sampleXs, tableFromSamples } from "../lib/table";
import type { Row, GraphSettings, TableRow } from "../state/model";
import type { SceneRow } from "../lib/types";
import { useGraph } from "../state/store";
import { graphSizeVariables } from "./scene";

const ROW = "__sample";

/** The scene request that evaluates the function defined by `latex` at each of `xs`, beside the whole document so its other definitions resolve. */
export function sampleRequest(rows: Row[], settings: Pick<GraphSettings, "angleMode" | "complex" | "decimalComma">, head: { name: string }, xs: number[], size?: { width: number; height: number }) {
  const doc = buildDocument(rows, { decimalComma: settings.decimalComma });
  const calls = xs.map(x => `${head.name}\\left(${x < 0 ? `\\left(${numberLatex(x)}\\right)` : numberLatex(x)}\\right)`).join(",");
  const expressions = [...doc.expressions, { id: ROW, source: `\\left[${calls}\\right]` }];
  return {
    operation: "scene", latex: true,
    viewport: { x_min: -10, x_max: 10, y_min: -10, y_max: 10 },
    options: { samples: 2, contour_resolution: 8, discontinuity_threshold: 8 },
    document: { expressions, angle_mode: settings.angleMode, complex_mode: settings.complex, hidden_graphs: expressions.map(e => e.id),
      ...(size ? { variables: graphSizeVariables(size) } : {}),
      ...(Object.keys(doc.regressions).length ? { regressions: doc.regressions } : {}) },
  };
}

/** The values the engine returned for the sample row: numbers, or null where the function is undefined. */
export function sampledValues(rows: SceneRow[], count: number): (number | null)[] {
  const row = rows.find(r => r.id === ROW);
  if (!row || row.error) throw new Error(row?.error ?? "The function could not be evaluated.");
  const list = row.value?.type === "list" ? row.value.value as { type: string; value?: unknown }[] : [];
  if (count === 1 && row.value?.type === "number") return [row.value.value as number];
  return Array.from({ length: count }, (_, i) => list[i]?.type === "number" && Number.isFinite(list[i].value) ? list[i].value as number : null);
}

/** Sample the function defined in `latex` over `[from, to]` into a new x/y table; the document is not changed. */
export async function tableFromFunction(latex: string, rows: Row[], settings: GraphSettings, from: number, to: number, count: number, signal?: AbortSignal): Promise<TableRow> {
  const head = functionHead(latex);
  if (!head) throw new Error("Only a function definition like f(x)=… can be sampled.");
  const xs = sampleXs(from, to, count);
  // A one-element list evaluates to a one-element list, so the shape is the same for every count.
  const out = await engine<{ rows: SceneRow[] }>(sampleRequest(rows, settings, head, xs, useGraph.getState().graphSize), signal);
  return tableFromSamples(xs, sampledValues(out.rows, xs.length), rows);
}
