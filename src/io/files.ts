import { postNotice } from "../lib/notice";
import { replacingDocument, useGraph } from "../state/store";
import { DEFAULT_CAMERA } from "../state/model";
import { applySavedGraph } from "./autosave";
import { currentGraph } from "./current";
import { previewOf } from "./policy";
import { saveFile } from "./save";
import { readGraph, type SavedGraph } from "./schema";
import { versionKept } from "./versions";

/** Largest graph file written or read. Pictures are embedded, so a file can be far larger than its expressions; the
 *  desktop host has the same limit (src-tauri/src/lib.rs). */
const MAX_BYTES = 128 * 1024 * 1024;

/** One dot only: Windows picks the app for a file by its last extension. */
export const GRAPH_FILE_EXTENSION = ".locus";
/** What graph files were saved as before; still opened. */
export const OLD_GRAPH_FILE_EXTENSION = ".locus.json";

export const graphFileName = (title: string) =>
  `${title.trim().replace(/[\\/:*?"<>|\x00-\x1f]+/g, "-").replace(/^\.+/, "").slice(0, 80) || "graph"}${GRAPH_FILE_EXTENSION}`;

/** The current document as the text of a graph file (indented for reading, or compact). */
export function serializeGraph(pretty = true): string {
  const graph = currentGraph();
  return pretty ? JSON.stringify(graph, null, 2) : JSON.stringify(graph);
}

/** Download the current graph, with its rows, settings and view, as a file. */
export function saveGraphFile() {
  let file = new Blob([serializeGraph()], { type: "application/json" });
  if (file.size > MAX_BYTES) file = new Blob([serializeGraph(false)], { type: "application/json" });
  if (file.size > MAX_BYTES) {
    postNotice("This graph is over the 128 MB limit for a file. Remove large pictures or split it before saving.");
    return;
  }
  void saveFile(file, graphFileName(useGraph.getState().title));
}

/** Replace the current document with a graph file's, and post what the person should know about it.
 *  Returns an error message, or null on success. */
export async function openGraphFile(file: File): Promise<string | null> {
  if (file.size > MAX_BYTES) return "That file is too large to be a graph.";
  let text: string;
  try { text = await file.text(); } catch { return "That file could not be read."; }
  const opened = openGraphText(text, file.name);
  if ("error" in opened) return opened.error;
  const note = await openedNote(opened);
  if (note) postNotice(note);
  return null;
}

/** Replace the current document with the graph in a file's text, or say why it cannot be. */
export function openGraphText(text: string, name = ""): Opened | { error: string } {
  let parsed: unknown;
  try { parsed = JSON.parse(text.replace(/^\uFEFF/, "")); } catch {
    // Cut short or altered, if it was one: its name or its first field says so.
    return { error: /\.locus(\.json)?$/i.test(name) || /^\s*\{\s*"title"\s*:/.test(text) ? "That graph file is damaged and cannot be read." : "That file is not a Locus graph." };
  }
  const opened = openGraphData(parsed);
  if (opened) return opened;
  if (isDesmosState(parsed)) return { error: "That is a Desmos graph. Paste its contents into Import from Desmos, in the File menu." };
  const rows = (parsed as { rows?: unknown } | null)?.rows;
  return { error: Array.isArray(rows) && rows.length ? "That graph file is damaged and cannot be read." : "That file is not a Locus graph." };
}

/** `Calc.getState()`, alone or in a saved graph's `{ state }`. */
function isDesmosState(value: unknown): boolean {
  const v = value as { state?: unknown; expressions?: { list?: unknown } } | null;
  return Array.isArray(v?.expressions?.list) || (!!v?.state && isDesmosState(v.state));
}

/** What opening a graph did: rows of it that could not be read, and the graph that was here before,
 *  unless there was nothing in it. */
export type Opened = { skipped: number; replaced: SavedGraph | null };

/** Replace the current document with a parsed graph (from a file or a shared link). Null if it
 *  is not a graph, leaving the document alone. */
export function openGraphData(parsed: unknown): Opened | null {
  const read = readGraph(parsed);
  if (!read) return null;
  const before = currentGraph();
  // Undo cannot reach back past an opened graph, so version history keeps the graph it replaces.
  replacingDocument();
  applySavedGraph(read.graph);
  // The opened document starts a fresh history rather than undoing into the old one.
  useGraph.setState({ past: [], future: [] });
  return { skipped: read.skipped, replaced: previewOf(before.rows, 1).length ? before : null };
}

/** What to tell the person after opening a graph; empty when there is nothing to say. */
export async function openedNote({ skipped, replaced }: Opened): Promise<string> {
  const notes: string[] = [];
  if (skipped) notes.push(`${skipped} damaged ${skipped === 1 ? "row was" : "rows were"} left out.`);
  if (replaced && await versionKept()) notes.push("The graph you had is in Version history, in the File menu.");
  else if (replaced) {
    // Nothing else holds the old graph, so Undo has to.
    const { settings, ...rest } = replaced;
    useGraph.setState((s) => ({ past: [{ camera: DEFAULT_CAMERA, ...rest, settings: { ...s.settings, ...settings } }, ...s.past] }));
    notes.push("Undo brings back the graph you had.");
  }
  return notes.join(" ");
}
