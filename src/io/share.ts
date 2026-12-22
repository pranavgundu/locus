import { isTauri } from "@tauri-apps/api/core";
import { openGraphData, openedNote, serializeGraph } from "./files";

/**
 * Sharing a graph as a link. The whole graph travels in the link's fragment (`#g=...`), compressed
 * and base64url-encoded, so there is no server, and a fragment is never sent to one: opening the
 * link loads the graph in the receiver's browser. Format: `#g=<version>.<data>`, version `1` being
 * deflate-compressed JSON and `0` plain JSON (for browsers without CompressionStream).
 */
const PARAM = "g";
/** Longest link the app will make. Chat apps and mail clients cut long links off. */
export const MAX_LINK_CHARS = 32_000;
/** Most JSON a link may expand to, so a small hostile link cannot inflate into memory. */
const MAX_JSON_BYTES = 8 * 1024 * 1024;
/** Where a link opens from the desktop app, which has no web address of its own. */
const SHARE_SITE = "https://locus.gundu.dev/";

const bytesToBase64Url = (bytes: Uint8Array) => {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
};
const base64UrlToBytes = (text: string) => {
  const binary = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(binary, (c) => c.charCodeAt(0));
};

const canCompress = () => typeof CompressionStream === "function" && typeof DecompressionStream === "function";

async function pump(bytes: Uint8Array, stream: CompressionStream | DecompressionStream, limit: number): Promise<Uint8Array> {
  const writer = stream.writable.getWriter();
  void writer.write(bytes as BufferSource).then(() => writer.close()).catch(() => {});
  const reader = stream.readable.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > limit) { await reader.cancel(); throw new Error("too large"); }
    chunks.push(value);
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) { out.set(chunk, at); at += chunk.length; }
  return out;
}

/** The fragment (without `#`) that carries the current graph, or why it cannot be shared. */
export async function shareFragment(): Promise<{ fragment: string; omitted?: number } | { error: string }> {
  // Pictures from the web are left out of links (see `withoutRemoteImages`), so say so now rather than at the other end.
  const stripped = withoutRemoteImages(JSON.parse(serializeGraph(false)));
  const omitted = stripped.removed;
  if (!(stripped.graph as { rows?: unknown[] }).rows?.length) return { error: "This graph holds only pictures from the web, which links leave out. Save it as a file instead." };
  const json = new TextEncoder().encode(JSON.stringify(stripped.graph));
  if (json.byteLength > MAX_JSON_BYTES) return { error: "This graph is too large to share as a link. Save it as a file instead." };
  let fragment: string;
  if (canCompress()) fragment = `${PARAM}=1.${bytesToBase64Url(await pump(json, new CompressionStream("deflate-raw"), MAX_JSON_BYTES))}`;
  else fragment = `${PARAM}=0.${bytesToBase64Url(json)}`;
  if (fragment.length > MAX_LINK_CHARS) return { error: "This graph is too large to share as a link (embedded images do that). Save it as a file instead." };
  return omitted ? { fragment, omitted } : { fragment };
}

/** The address a share link opens, without the fragment. */
export const shareBase = () => (isTauri() ? SHARE_SITE : `${location.origin}${location.pathname}`);

/** Read the graph in a location hash. Null if the hash is not a share link; an error message if it
 *  is one that cannot be read. */
export async function readShareFragment(hash: string): Promise<{ graph: unknown } | { error: string } | null> {
  // Flags may follow the graph (`#g=...&play=1`, see src/lib/present.ts); they are not part of it.
  const match = new RegExp(`^#?${PARAM}=([01])\\.([A-Za-z0-9_-]+)(?:&[\\w-]+(?:=[\\w.-]*)?)*$`).exec(hash);
  if (!match) return hash.replace(/^#/, "").startsWith(`${PARAM}=`) ? { error: "That link is not a Locus graph." } : null;
  const bad = { error: "That link is damaged or not a Locus graph." };
  try {
    let bytes: Uint8Array = base64UrlToBytes(match[2]);
    if (match[1] === "1") {
      if (!canCompress()) return { error: "This browser cannot open compressed graph links." };
      bytes = await pump(bytes, new DecompressionStream("deflate-raw"), MAX_JSON_BYTES);
    } else if (bytes.length > MAX_JSON_BYTES) return bad;
    return { graph: JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)) };
  } catch {
    return bad;
  }
}

/** A link or embed is opened by whoever receives it, so a picture it points at on the web would make
 *  every viewer's browser contact that address. Links keep only embedded (data:) pictures; graph
 *  files the user opens themselves may still use web addresses. */
export function withoutRemoteImages(graph: unknown): { graph: unknown; removed: number } {
  const rows = (graph as { rows?: unknown } | null)?.rows;
  if (!graph || typeof graph !== "object" || !Array.isArray(rows)) return { graph, removed: 0 };
  const kept = rows.filter((r) => !(r && typeof r === "object" && (r as { kind?: unknown }).kind === "image"
    && !/^data:/i.test(String((r as { src?: unknown }).src ?? ""))));
  return { graph: { ...graph, rows: kept }, removed: rows.length - kept.length };
}
const LEFT_OUT = "Pictures from the web were left out.";

/** Open the graph a location hash carries, replacing the current one (version history keeps it).
 *  Returns null if the hash is no share link, true if a graph was opened, else what to say: the
 *  error, or what the person should know about the graph that opened. */
export async function openSharedHash(hash: string): Promise<true | string | null> {
  const result = await readShareFragment(hash);
  if (!result) return null;
  if ("error" in result) return result.error;
  const { graph, removed } = withoutRemoteImages(result.graph);
  const opened = openGraphData(graph);
  if (opened) return [removed ? LEFT_OUT : "", await openedNote(opened)].filter(Boolean).join(" ") || true;
  return removed ? "That link held only pictures from the web, which were left out." : "That link is not a Locus graph.";
}

/** Copy a link to the current graph (or hand it to the system share sheet on a phone). Returns a
 *  message for the toolbar. */
export async function shareGraph(useShareSheet = false): Promise<string> {
  const made = await shareFragment();
  if ("error" in made) return made.error;
  const url = `${shareBase()}#${made.fragment}`;
  if (useShareSheet && typeof navigator.share === "function") {
    try { await navigator.share({ title: "Locus graph", url }); return ""; } catch (e) { if ((e as Error)?.name === "AbortError") return ""; }
  }
  try { await navigator.clipboard.writeText(url); return made.omitted ? `Link copied. ${LEFT_OUT}` : "Link copied"; } catch { return "Could not copy the link."; }
}

/** The address an embedded copy of the graph loads from. */
export function embedUrl(fragment: string, options: { list?: boolean; theme?: "light" | "dark" | null } = {}): string {
  const query = new URLSearchParams();
  query.set("embed", options.list ? "list" : "1");
  if (options.theme) query.set("theme", options.theme);
  // An embed lives on other websites for good, so it never points at a local or preview address.
  const base = isTauri() || location.origin === new URL(SHARE_SITE).origin ? shareBase() : SHARE_SITE;
  return `${base}?${query}#${fragment}`;
}

const escapeAttribute = (text: string) => text.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** The HTML to paste into a page to show the graph. */
export function embedSnippet({ url, title, width, height }: { url: string; title: string; width: number; height: number }): string {
  return `<iframe src="${escapeAttribute(url)}" title="${escapeAttribute(title.trim() || "Locus graph")}" width="${width}" height="${height}" style="border:1px solid #ccc;border-radius:6px;max-width:100%" loading="lazy" allowfullscreen></iframe>`;
}
