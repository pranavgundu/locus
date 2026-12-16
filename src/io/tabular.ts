import { MAX_IMPORT_BYTES, importDelimited } from "../lib/csv";
import { postNotice } from "../lib/notice";
import { tableFromImport } from "../lib/table";
import { useGraph } from "../state/store";

/** Whether a file looks like delimited text rather than a graph or a picture. */
export const isDataFile = (file: File) => /\.(csv|tsv|txt)$/i.test(file.name) || /^text\/(csv|tab-separated-values)/.test(file.type);

/** Read a CSV or TSV file into a new table row, and say what was skipped or cut. */
export async function importDataFile(file: File): Promise<boolean> {
  try {
    if (file.size > MAX_IMPORT_BYTES) throw new Error("That file is over 4 MB. Split it, or keep the rows you need.");
    const imported = importDelimited(await file.text());
    const s = useGraph.getState();
    const { table, note } = tableFromImport(imported, s.rows, file.name);
    if (note) s.insertRow(note, null, false);
    s.insertRow(table, note?.id ?? null);
    const rows = imported.columns[0].length;
    postNotice(`Imported ${rows.toLocaleString()} rows, ${imported.columns.length} ${imported.columns.length === 1 ? "column" : "columns"} from ${file.name}.${imported.messages.length ? " " + imported.messages.join(" ") : ""}`);
    return true;
  } catch (e) {
    postNotice(e instanceof Error ? e.message : String(e));
    return false;
  }
}
