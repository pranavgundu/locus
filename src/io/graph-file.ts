import { replacingDocument, useGraph } from "../state/store";
import { applySavedGraph, readSavedGraph } from "./autosave";
import type { SavedGraph } from "./saved-graph";

/** Largest graph file the calculator will read; a document is a few hundred kilobytes at most. */
const MAX_BYTES = 32 * 1024 * 1024;

export const GRAPH_FILE_EXTENSION = ".locus.json";

const fileName = (title: string) =>
  `${title.trim().replace(/[\\/:*?"<>|\x00-\x1f]+/g, "-").replace(/^\.+/, "").slice(0, 80) || "graph"}${GRAPH_FILE_EXTENSION}`;

/** The current document as the text of a graph file. */
export function serializeGraph(): string {
  const s = useGraph.getState();
  const graph: SavedGraph = { title: s.title, rows: s.rows, settings: s.settings, view: s.view, mode: s.mode, camera: s.camera };
  return JSON.stringify(graph, null, 2);
}

/** Download the current graph, with its rows, settings and view, as a file. */
export function saveGraphFile() {
  const url = URL.createObjectURL(new Blob([serializeGraph()], { type: "application/json" }));
  const link = Object.assign(document.createElement("a"), { href: url, download: fileName(useGraph.getState().title) });
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** Replace the current document with a graph file's. Returns an error message, or null on success. */
export async function openGraphFile(file: File): Promise<string | null> {
  if (file.size > MAX_BYTES) return "That file is too large to be a graph.";
  let parsed: unknown;
  try { parsed = JSON.parse(await file.text()); } catch { return "That file is not a Locus graph."; }
  const graph = readSavedGraph(parsed);
  if (!graph) return "That file is not a Locus graph.";
  // Undo cannot reach back past an opened file, so version history keeps the graph it replaces.
  replacingDocument();
  applySavedGraph(graph);
  // The opened document starts a fresh history rather than undoing into the old one.
  useGraph.setState({ past: [], future: [] });
  return null;
}
