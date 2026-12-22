import { postNotice } from "../lib/notice";
import { rowsHeld } from "./current";
import { openGraphFile } from "./files";
import { addPicture } from "./picture";
import { importDataFile, isDataFile } from "./tabular";

const isGraphFile = (file: File) => /\.(locus|json)$/i.test(file.name) || file.type === "application/json";

/** Files dropped anywhere in the window: a graph opens, tables and pictures are added to the graph.
 *  Every file drop is handled, as the browser would leave the app to show the file instead. An
 *  embed passes false: it takes no files. */
export function startDrops(accept = true) {
  // A picture dragged from the page itself also counts as a file; it is not one being brought in.
  let own = false;
  const files = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files");
  const over = (e: DragEvent) => {
    if (!files(e)) return;
    e.preventDefault();
    e.dataTransfer!.dropEffect = own || !accept ? "none" : "copy";
  };
  const drop = (e: DragEvent) => {
    if (!files(e)) return;
    e.preventDefault();
    // Read now: the list is emptied once the event is over.
    if (accept && !own) void openDropped([...e.dataTransfer!.files]);
  };
  const start = () => { own = true; }, end = () => { own = false; };
  const events = [["dragstart", start], ["dragend", end], ["dragover", over], ["drop", drop]] as const;
  for (const [name, run] of events) window.addEventListener(name, run as EventListener);
  return () => { for (const [name, run] of events) window.removeEventListener(name, run as EventListener); };
}

export async function openDropped(files: File[]) {
  // An animation export is stepping through the graph.
  if (rowsHeld()) { postNotice("Wait for the export to finish, then drop the file again."); return; }
  const graph = files.find(isGraphFile);
  if (graph) {
    const error = await openGraphFile(graph);
    if (error) postNotice(error);
    // One graph at a time; tables and pictures dropped with it go into it.
    if (error) return;
  }
  const problems: string[] = [];
  for (const file of files) {
    if (isGraphFile(file)) continue;
    if (isDataFile(file)) { await importDataFile(file); continue; }
    if (!file.type.startsWith("image/")) { problems.push(`Locus cannot open ${file.name}. Drop a .locus graph, a .csv or .tsv table, or a picture.`); continue; }
    try { await addPicture(file); } catch (e) { problems.push(e instanceof Error ? e.message : String(e)); }
  }
  if (problems.length) postNotice(problems.join(" "));
}
