/** Where rows go in the list: moving them past each other, into and out of folders, and the place a drag
 *  points at. Pure functions over the rows; the store turns the result into an undo step. */
import { blockEnd, subtreeIds, type Row } from "./model";

/** A place in the list: before this row (or at the end), directly inside this folder. */
export type Place = { before: string | null; folder?: string };

/** The given rows in list order, without those that already move with a folder among them. */
export function topRows(rows: Row[], ids: Iterable<string>): Row[] {
  const picked = new Set(ids), moving = subtreeIds(rows, picked);
  return rows.filter((r) => picked.has(r.id) && !(r.folder && moving.has(r.folder)));
}

/** The first row after a row's block that is not itself moving. */
function nextStill(rows: Row[], id: string, moving: Set<string>): string | null {
  const end = rows.findIndex((r) => r.id === blockEnd(rows, id));
  return rows.slice(end + 1).find((r) => !moving.has(r.id))?.id ?? null;
}

/** Each of the rows one step past its neighbour in the same folder. Rows next to each other move together,
 *  and stop together at the end of their folder. */
export function shiftRows(rows: Row[], ids: Iterable<string>, dir: -1 | 1): Row[] {
  const picked = new Set(topRows(rows, ids).map((r) => r.id));
  const folders = new Set(rows.flatMap((r) => (r.kind === "folder" ? [r.id] : [])));
  const inside = new Map<string | undefined, Row[]>();
  for (const r of rows) {
    const parent = r.folder && folders.has(r.folder) ? r.folder : undefined;
    inside.set(parent, [...(inside.get(parent) ?? []), r]);
  }
  for (const siblings of inside.values()) {
    if (dir > 0) siblings.reverse();
    for (let i = 1; i < siblings.length; i++) {
      if (picked.has(siblings[i].id) && !picked.has(siblings[i - 1].id)) [siblings[i - 1], siblings[i]] = [siblings[i], siblings[i - 1]];
    }
    if (dir > 0) siblings.reverse();
  }
  const out: Row[] = [];
  const write = (parent: string | undefined) => {
    for (const r of inside.get(parent) ?? []) { out.push(r); if (r.kind === "folder") write(r.id); }
  };
  write(undefined);
  // A damaged save whose folders contain each other has rows no walk from the top reaches.
  return out.length === rows.length ? out : rows;
}

/** Into the folder just above the rows, at its end; else into the one just below, at its start. */
export function placeInside(rows: Row[], ids: Iterable<string>): { ids: string[]; to: Place } | null {
  const top = topRows(rows, ids), folder = top[0]?.folder;
  const picked = top.filter((r) => r.folder === folder).map((r) => r.id);
  if (!picked.length) return null;
  const siblings = rows.filter((r) => r.folder === folder), moving = subtreeIds(rows, picked);
  const above = siblings[siblings.findIndex((r) => r.id === picked[0]) - 1];
  if (above?.kind === "folder") return { ids: picked, to: { before: nextStill(rows, above.id, moving), folder: above.id } };
  const below = siblings[siblings.findIndex((r) => r.id === picked.at(-1)) + 1];
  if (below?.kind !== "folder") return null;
  return { ids: picked, to: { before: rows[rows.findIndex((r) => r.id === below.id) + 1]?.id ?? null, folder: below.id } };
}

/** Out of the folder the rows are in, to just after it. */
export function placeOutside(rows: Row[], ids: Iterable<string>): { ids: string[]; to: Place } | null {
  const top = topRows(rows, ids), folder = top.find((r) => r.folder)?.folder;
  const around = rows.find((r) => r.id === folder);
  if (!around) return null;
  const picked = top.filter((r) => r.folder === folder).map((r) => r.id);
  return { ids: picked, to: { before: nextStill(rows, around.id, subtreeIds(rows, picked)), folder: around.folder } };
}

/** What a drag points at: the place, and the edge of the row where the list draws it. */
export type Drop = Place & { mark: { id: string; edge: "top" | "bottom" } | null };

/** The place for a pointer `at` (0 top, 1 bottom) down a row. The top quarter of a folder's header is before
 *  the folder and the rest of it is inside; the halves of any other row are before and after it, in its folder,
 *  so the lower half of a folder's last row is the folder's end and the row below it is outside. */
export function dropAt(rows: Row[], id: string, at: number, moving: Set<string>): Drop | null {
  const row = rows.find((r) => r.id === id);
  if (!row || moving.has(id)) return null;
  if (at < (row.kind === "folder" ? 0.25 : 0.5)) return { before: id, folder: row.folder, mark: { id, edge: "top" } };
  const next = rows.slice(rows.indexOf(row) + 1).find((r) => !moving.has(r.id))?.id ?? null;
  return { before: next, folder: row.kind === "folder" ? id : row.folder, mark: { id, edge: "bottom" } };
}
