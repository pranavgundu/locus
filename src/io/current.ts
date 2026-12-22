import { useGraph } from "../state/store";
import type { Row } from "../state/model";
import type { SavedGraph } from "./schema";

/** The rows to save while something drives the live ones: an animation export steps a slider
 *  through the real document, and those steps are not the person's edits. */
let held: Row[] | null = null;
export function holdRows(rows: Row[] | null) { held = rows; }
export const rowsHeld = () => held !== null;

/** The document as every kind of save (autosave, version history, files, links) stores it. */
export function currentGraph(): SavedGraph {
  const s = useGraph.getState();
  return { title: s.title, rows: held ?? s.rows, settings: s.settings, view: s.view, mode: s.mode, camera: s.camera };
}
