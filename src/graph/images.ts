import { conditionHolds, conditionsFor, imageFieldId } from "../engine/document";
import type { ImageField, ImageRow, Row } from "../state/model";
import { hiddenFolderIds } from "../state/model";
import type { SceneRow, Value } from "../lib/types";

/** Where an image row sits, in graph units: center, signed size (negative mirrors), angle in
 *  radians counterclockwise, and opacity. */
export type ImagePlacement = { row: ImageRow; x: number; y: number; width: number; height: number; angle: number; opacity: number };

const number = (v: Value | null | undefined) => v?.type === "number" && Number.isFinite(v.value as number) ? v.value as number : undefined;

/** Placement of every shown image, from the engine's values of its fields. An empty field
 *  takes the Desmos default; a field that is undefined (or still evaluating) hides the image. */
export function imagePlacements(rows: Row[], scene: Map<string, SceneRow> | undefined, degrees: boolean): ImagePlacement[] {
  const hiddenFolders = hiddenFolderIds(rows);
  const byId = new Map(rows.map((r) => [r.id, r]));
  return rows.flatMap((row) => {
    if (row.kind !== "image" || row.hidden || !row.src || (row.folder && hiddenFolders.has(row.folder))) return [];
    // A show-when condition on the image or a folder around it that is false hides it.
    if (!conditionsFor(byId, row).every((id) => conditionHolds(scene?.get(id)))) return [];
    const value = (field: ImageField) => row[field].trim() ? scene?.get(imageFieldId(row.id, field))?.value ?? undefined : null;
    const center = value("center");
    const [x, y] = center === null ? [0, 0] : center?.type === "point" ? center.value as [number, number] : [NaN, NaN];
    const width = value("width") === null ? 10 : number(value("width"));
    const height = value("height") === null ? 10 : number(value("height"));
    const angle = value("angle") === null ? 0 : number(value("angle"));
    const opacity = value("opacity") === null ? 1 : number(value("opacity"));
    if (!Number.isFinite(x) || !Number.isFinite(y) || width === undefined || height === undefined || angle === undefined || opacity === undefined) return [];
    if (!width || !height) return [];
    return [{ row, x, y, width, height, angle: degrees ? angle * Math.PI / 180 : angle, opacity: Math.min(1, Math.max(0, opacity)) }];
  });
}
