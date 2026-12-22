import { postNotice } from "../lib/notice";
import { replacingDocument, useGraph } from "../state/store";
import { applySavedGraph, readSavedGraph } from "./autosave";
import { saveFile } from "./save";
import type { SavedGraph } from "./schema";

/** Largest graph file the calculator will read; a document is a few hundred kilobytes at most. */
const MAX_BYTES = 32 * 1024 * 1024;

/** One dot only: Windows picks the app for a file by its last extension. */
export const GRAPH_FILE_EXTENSION = ".locus";
/** What graph files were saved as before; still opened. */
export const OLD_GRAPH_FILE_EXTENSION = ".locus.json";

export const graphFileName = (title: string) =>
  `${title.trim().replace(/[\\/:*?"<>|\x00-\x1f]+/g, "-").replace(/^\.+/, "").slice(0, 80) || "graph"}${GRAPH_FILE_EXTENSION}`;

/** The current document as the text of a graph file (indented for reading, or compact). */
export function serializeGraph(pretty = true): string {
  const s = useGraph.getState();
  const graph: SavedGraph = { title: s.title, rows: s.rows, settings: s.settings, view: s.view, mode: s.mode, camera: s.camera };
  return pretty ? JSON.stringify(graph, null, 2) : JSON.stringify(graph);
}

/** Download the current graph, with its rows, settings and view, as a file. */
export function saveGraphFile() {
  let file = new Blob([serializeGraph()], { type: "application/json" });
  if (file.size > MAX_BYTES) file = new Blob([serializeGraph(false)], { type: "application/json" });
  if (file.size > MAX_BYTES) {
    postNotice("Graph exceeds the 32 MiB file limit. Remove large images or split the graph before saving.");
    return;
  }
  void saveFile(file, graphFileName(useGraph.getState().title));
}

/** Replace the current document with a graph file's. Returns an error message, or null on success. */
export async function openGraphFile(file: File): Promise<string | null> {
  if (file.size > MAX_BYTES) return "That file is too large to be a graph.";
  let parsed: unknown;
  try { parsed = JSON.parse(await file.text()); } catch { return "That file is not a Locus graph."; }
  return openGraphData(parsed) ? null : "That file is not a Locus graph.";
}

/** Replace the current document with a parsed graph (from a file or a shared link). False if it
 *  is not a graph, leaving the document alone. */
export function openGraphData(parsed: unknown): boolean {
  const graph = readSavedGraph(parsed);
  if (!graph) return false;
  // Undo cannot reach back past an opened graph, so version history keeps the graph it replaces.
  replacingDocument();
  applySavedGraph(graph);
  // The opened document starts a fresh history rather than undoing into the old one.
  useGraph.setState({ past: [], future: [] });
  return true;
}
