import { rowSource } from "../engine/document";
import type { Row } from "../state/model";

/** Serialize expression rows using the same structured matrix source as evaluation. */
export function latexForRows(rows: Row[]) {
  return rows.flatMap(row => {
    if (row.kind !== "expression") return [];
    const source = rowSource(row);
    return source ? [source] : [];
  }).join("\n");
}

/** Clipboard access can be denied by browser permissions or document focus. */
export async function copyLatex(rows: Row[], writeText?: (value: string) => Promise<void>) {
  try {
    await (writeText ?? navigator.clipboard.writeText.bind(navigator.clipboard))(latexForRows(rows));
    return true;
  } catch {
    return false;
  }
}
