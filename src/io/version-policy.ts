/**
 * What version history keeps: pure rules, separate from storage so they can be tested.
 */
import type { Row } from "../state/model";
import type { SavedGraph } from "./saved-graph";

/** What the history list shows for a version without reading the whole graph. */
export type VersionMeta = {
  id: number;
  /** The graph it belongs to: a document keeps one id while it is edited, and a new or
   *  opened document gets a new one, so each graph's history is thinned on its own. */
  doc: string;
  at: number;
  title: string;
  rows: number;
  preview: Preview[];
  bytes: number;
  hash: string;
};
export type Preview = { math: string } | { text: string };

const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;
/** At most this many versions are kept, across every graph. */
export const MAX_VERSIONS = 300;
/** And at most this many bytes of graphs; pictures are embedded, so a version can be large. */
export const MAX_BYTES = 80 * 1024 * 1024;

/** FNV-1a over the text, with its length: enough to tell a changed document from an unchanged one. */
export function hashText(text: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193);
  return `${(h >>> 0).toString(36)}:${text.length}`;
}

/** A new tab's untouched graph: nothing worth keeping. */
export function isStarter(graph: Pick<SavedGraph, "title" | "rows">, defaultTitle: string): boolean {
  return graph.title.trim() === defaultTitle && graph.rows.every((r) => r.kind === "expression" && !r.latex.trim());
}

/** The first few rows with something in them, to tell versions apart at a glance. */
export function previewOf(rows: Row[], count = 3): Preview[] {
  const out: Preview[] = [];
  for (const r of rows) {
    if (out.length >= count) break;
    if (r.kind === "expression" && r.latex.trim()) out.push({ math: r.latex });
    else if (r.kind === "note" && r.text.trim()) out.push({ text: r.text.trim().slice(0, 80) });
    else if (r.kind === "folder" && r.title.trim()) out.push({ text: r.title.trim() });
    else if (r.kind === "table") out.push({ text: "Table" });
    else if (r.kind === "image") out.push({ text: r.name || "Image" });
  }
  return out;
}

/**
 * The versions to delete. Within each graph: everything from the last hour, the newest in
 * each ten minutes for a day, the newest each day for a month, then the newest each week.
 * Across graphs, the oldest go first once there are too many or they take too much space,
 * though each graph's newest version stays while any older version of another graph is left.
 */
export function versionsToDrop(metas: VersionMeta[], now: number): Set<number> {
  const drop = new Set<number>();
  const bucket = (age: number, at: number) =>
    age < HOUR ? `all:${at}` : age < DAY ? `10m:${Math.floor(at / (10 * MINUTE))}` : age < 30 * DAY ? `d:${Math.floor(at / DAY)}` : `w:${Math.floor(at / (7 * DAY))}`;
  const byDoc = new Map<string, VersionMeta[]>();
  for (const m of metas) byDoc.set(m.doc, [...(byDoc.get(m.doc) ?? []), m]);
  for (const list of byDoc.values()) {
    const seen = new Set<string>();
    for (const m of [...list].sort((a, b) => b.at - a.at || b.id - a.id)) {
      const key = bucket(now - m.at, m.at);
      if (seen.has(key)) drop.add(m.id);
      else seen.add(key);
    }
  }
  const kept = metas.filter((m) => !drop.has(m.id));
  const newest = new Set([...byDoc.values()].map((list) => list.reduce((a, b) => (b.at > a.at || (b.at === a.at && b.id > a.id) ? b : a)).id));
  // Oldest first, other versions before any graph's newest.
  const order = [...kept].sort((a, b) => Number(newest.has(a.id)) - Number(newest.has(b.id)) || a.at - b.at || a.id - b.id);
  let count = kept.length, bytes = kept.reduce((n, m) => n + m.bytes, 0);
  for (const m of order) {
    if (count <= MAX_VERSIONS && bytes <= MAX_BYTES) break;
    // Never the very newest version saved.
    if (m === order[order.length - 1]) break;
    drop.add(m.id);
    count--;
    bytes -= m.bytes;
  }
  return drop;
}
